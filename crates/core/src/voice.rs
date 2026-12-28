//! Voz: transformar o áudio dele em texto e o texto da Emma em áudio.
//! Usa um provedor já cadastrado. O áudio só passa pela memória, nunca vai para o disco.

use crate::model::Provider;
use crate::provider::{error_text, http_builder, status_hint};
use crate::{err, Engine, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::time::Duration;

/// `provider_id` fala e `hear_id` ouve. Vazio em `hear_id` é o mesmo que fala.
const FIELDS: [&str; 5] = ["provider_id", "hear_id", "hear", "speak", "voice"];
/// O maior texto que todos os serviços conhecidos aceitam de uma vez.
const MAX_TEXT: usize = 4000;

/// Um serviço de voz pronto para usar.
#[derive(Debug, Clone, Default)]
pub struct Voice {
    /// "openai" para os compatíveis e o Gemini, "fish" ou "elevenlabs" para os que só têm voz.
    pub kind: String,
    pub base_url: String,
    pub key: String,
    /// Modelo que ouve, modelo que fala e nome da voz. Vazio quando o serviço não tem.
    pub hear: String,
    pub speak: String,
    pub voice: String,
}

/// Serviços que só têm voz e nunca respondem no chat.
pub fn only_voice(kind: &str) -> bool {
    ["fish", "elevenlabs"].contains(&kind)
}

/// Modelo que ouve, modelo que fala e voz de cada serviço conhecido, quando a pessoa não escolhe.
fn defaults(p: &Provider) -> [&'static str; 3] {
    let url = p.base_url.as_str();
    if p.kind == "fish" {
        ["transcribe-2-pro", "s3-pro", ""]
    } else if p.kind == "elevenlabs" {
        ["scribe_v3", "eleven_v4", ""]
    } else if url.contains("api.venice.ai") {
        ["openai/whisper-large-v3", "tts-kokoro", "pf_dora"]
    } else if gemini(url) {
        ["gemini-3.8-flash", "gemini-3.8-flash-tts", "Kore"]
    } else if url.contains("api.openai.com") {
        ["gpt-transcribe", "gpt-4o-mini-tts", "nova"]
    } else if url.contains("api.groq.com") {
        ["whisper-large-v3-turbo", "", ""]
    } else {
        ["", "", ""]
    }
}
fn gemini(url: &str) -> bool {
    url.contains("generativelanguage.googleapis.com")
}

/// Escolhas guardadas, com o que vale de verdade para cada campo vazio.
pub fn state(e: &Engine) -> Result<Value> {
    let mut saved = json!({});
    for k in FIELDS {
        saved[k] = json!(e.db.setting(&format!("voice_{k}"))?.unwrap_or_default());
    }
    let get = |k: &str| saved[k].as_str().unwrap_or("").to_string();
    let all: Vec<_> = e.db.providers()?.into_iter().filter(|p| p.kind != "anthropic").collect();
    let has_key = |p: &Provider| e.secrets.get(&p.id).map(|k| k.is_some()).unwrap_or(false);
    // Sem escolha, o primeiro serviço com chave que já vem com uma voz pronta.
    let speaker = match get("provider_id").as_str() {
        "" => all.iter().find(|p| has_key(p) && !defaults(p)[2].is_empty()),
        id => all.iter().find(|p| p.id == id),
    };
    let listener = match get("hear_id").as_str() {
        "" => speaker,
        id => all.iter().find(|p| p.id == id),
    };
    let or = |k: &str, p: Option<&Provider>, i: usize| match get(k) {
        v if v.is_empty() => p.map(|p| defaults(p)[i]).unwrap_or("").to_string(),
        v => v,
    };
    let now = json!({"hear": or("hear", listener, 0), "speak": or("speak", speaker, 1), "voice": or("voice", speaker, 2)});
    let who = |p: Option<&Provider>| p.map(|p| json!({"id": p.id, "name": p.name}));
    // Nesses serviços não existe voz padrão: a pessoa escolhe uma das dela.
    let picked = speaker.is_some_and(|p| !only_voice(&p.kind) || now["voice"] != "");
    saved["using"] = json!(who(speaker));
    saved["listening"] = json!(who(listener));
    saved["can_hear"] = json!(listener.is_some() && now["hear"] != "");
    saved["can_speak"] = json!(picked && now["speak"] != "");
    saved["now"] = now;
    Ok(saved)
}

pub fn save(e: &Engine, a: &Value) -> Result<()> {
    for k in FIELDS {
        let v = a[k].as_str().unwrap_or("").trim();
        // Colar o endereço da página da voz no Fish Audio também serve.
        let v = if k == "voice" && v.contains("fish.audio/") { voice_code(v) } else { v };
        e.db.set_setting(&format!("voice_{k}"), v)?;
    }
    Ok(())
}
fn voice_code(link: &str) -> &str {
    link.split(|c: char| !c.is_ascii_hexdigit()).find(|s| s.len() == 32).unwrap_or(link)
}

fn open(e: &Engine, id: &str) -> Result<Voice> {
    let p = e.db.provider(id)?;
    Ok(Voice { kind: p.kind, base_url: p.base_url, key: e.secrets.get(id)?.unwrap_or_default(), ..Default::default() })
}
/// O serviço que vai falar (`"using"`) ou ouvir (`"listening"`).
pub fn pick(e: &Engine, role: &str) -> Result<Voice> {
    let s = state(e)?;
    let Some(id) = s[role]["id"].as_str() else {
        return err("Falta um serviço de voz. Cadastre ElevenLabs, Fish Audio, Venice, Gemini ou OpenAI e escolha em Configurações, Voz.");
    };
    if role == "using" && s["can_speak"] != true {
        return err("Falta escolher a voz em Configurações, Voz.");
    }
    let now = |k: &str| s["now"][k].as_str().unwrap_or("").to_string();
    Ok(Voice { hear: now("hear"), speak: now("speak"), voice: now("voice"), ..open(e, id)? })
}

/// Vozes que a pessoa já tem no serviço.
pub async fn list(e: &Engine, id: &str) -> Result<Value> {
    let v = open(e, id)?;
    if v.kind == "elevenlabs" {
        let rb = v.auth(http()?.get(v.url("v2/voices?voice_type=non-default&page_size=100")));
        let got: Value = serde_json::from_slice(&ok(send(rb).await?)?.1)?;
        return Ok(got["voices"].as_array().into_iter().flatten().map(|i| json!({"id": i["voice_id"], "name": i["name"]})).collect());
    }
    if v.kind != "fish" {
        return Ok(json!([]));
    }
    let rb = v.auth(http()?.get(v.url("model?self=true&page_size=100&sort_by=created_at")));
    let got: Value = serde_json::from_slice(&ok(send(rb).await?)?.1)?;
    let ready = got["items"].as_array().into_iter().flatten().filter(|i| i["type"] != "svc" && i["state"] != "failed");
    Ok(ready.map(|i| json!({"id": i["_id"], "name": i["title"]})).collect())
}

/// Quem gera o som aos poucos manda o WAV com tamanho de mentira no começo, e nem todo tocador aceita.
fn fix_wav(b: &mut [u8]) {
    if b.len() < 44 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return;
    }
    let len = b.len();
    b[4..8].copy_from_slice(&((len - 8) as u32).to_le_bytes());
    let mut at = 12;
    while at + 8 <= len {
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        if &b[at..at + 4] == b"data" {
            if size == 0 || size > len - at - 8 {
                b[at + 4..at + 8].copy_from_slice(&((len - at - 8) as u32).to_le_bytes());
            }
            return;
        }
        at += 8 + size + size % 2;
    }
}

/// Tira marcas como `<|speaker:0|>`, que alguns serviços põem na transcrição.
fn unmarked(mut t: String) -> String {
    while let Some(a) = t.find("<|") {
        let Some(z) = t[a..].find("|>") else { break };
        t.replace_range(a..a + z + 2, "");
    }
    t
}

fn http() -> Result<reqwest::Client> {
    http_builder().timeout(Duration::from_secs(90)).build().map_err(|e| Error(format!("Não foi possível iniciar a conexão segura: {e}")))
}

async fn send(rb: reqwest::RequestBuilder) -> Result<(u16, String, Vec<u8>)> {
    let off = |e: reqwest::Error| Error(if e.is_timeout() { "O serviço de voz demorou demais para responder.".into() } else { format!("Sem conexão com o serviço de voz: {}", e.without_url()) });
    let r = rb.send().await.map_err(off)?;
    let mime = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    Ok((r.status().as_u16(), mime, r.bytes().await.map_err(off)?.to_vec()))
}
fn ok(got: (u16, String, Vec<u8>)) -> Result<(String, Vec<u8>)> {
    match got.0 {
        s if s >= 400 => err(format!("Voz: {} [{s}]: {}", status_hint(s), error_text(&String::from_utf8_lossy(&got.2)))),
        _ => Ok((got.1, got.2)),
    }
}

impl Voice {
    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base_url.trim_end_matches('/'))
    }
    /// O Gemini fala pela API própria dele, no mesmo endereço sem o "/openai".
    async fn gemini(&self, model: &str, body: Value) -> Result<Value> {
        let base = self.base_url.trim_end_matches('/').trim_end_matches("/openai");
        let model = model.trim_start_matches("models/");
        let rb = http()?.post(format!("{base}/models/{model}:generateContent")).header("x-goog-api-key", &self.key).json(&body);
        Ok(serde_json::from_slice(&ok(send(rb).await?)?.1)?)
    }
    fn post(&self, path: &str) -> Result<reqwest::RequestBuilder> {
        Ok(self.auth(http()?.post(self.url(path))))
    }
    fn auth(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self.kind.as_str() {
            _ if self.key.is_empty() => rb,
            "elevenlabs" => rb.header("xi-api-key", &self.key),
            _ => rb.bearer_auth(&self.key),
        }
    }

    /// WAV para texto.
    pub async fn hear(&self, wav: Vec<u8>) -> Result<String> {
        if self.hear.is_empty() {
            return err("Este serviço de voz não ouve áudio. Escolha outro em Configurações, Voz.");
        }
        let text = if self.kind == "elevenlabs" {
            let file = reqwest::multipart::Part::bytes(wav).file_name("fala.wav").mime_str("audio/wav").map_err(|e| Error(e.to_string()))?;
            let form = reqwest::multipart::Form::new().part("file", file).text("model_id", self.hear.clone()).text("language_code", "pt").text("tag_audio_events", "false");
            let (_, b) = ok(send(self.post("v1/speech-to-text")?.multipart(form)).await?)?;
            serde_json::from_slice::<Value>(&b)?["text"].as_str().unwrap_or("").to_string()
        } else if self.kind == "fish" {
            let file = reqwest::multipart::Part::bytes(wav).file_name("fala.wav").mime_str("audio/wav").map_err(|e| Error(e.to_string()))?;
            let form = reqwest::multipart::Form::new().part("audio", file).text("language", "pt").text("diarize", "false").text("tag_audio_events", "false");
            let (_, b) = ok(send(self.post("v1/asr")?.header("model", &self.hear).multipart(form)).await?)?;
            unmarked(serde_json::from_slice::<Value>(&b)?["text"].as_str().unwrap_or("").to_string())
        } else if gemini(&self.base_url) {
            let v = self.gemini(&self.hear, json!({"contents": [{"role": "user", "parts": [
                {"inline_data": {"mime_type": "audio/wav", "data": STANDARD.encode(&wav)}},
                {"text": "Transcreva este áudio palavra por palavra, em português do Brasil, com pontuação. Não responda ao que é dito e não comente: devolva só a transcrição. Se não houver fala, devolva vazio."},
            ]}]})).await?;
            v["candidates"][0]["content"]["parts"].as_array().into_iter().flatten().filter(|p| p["thought"] != true).filter_map(|p| p["text"].as_str()).collect::<String>()
        } else {
            let file = reqwest::multipart::Part::bytes(wav).file_name("fala.wav").mime_str("audio/wav").map_err(|e| Error(e.to_string()))?;
            let form = reqwest::multipart::Form::new().part("file", file).text("model", self.hear.clone());
            // Só os Whisper aceitam a dica de língua neste campo; os outros descobrem sozinhos.
            let form = if self.hear.contains("whisper") { form.text("language", "pt") } else { form };
            let (_, b) = ok(send(self.post("audio/transcriptions")?.multipart(form)).await?)?;
            serde_json::from_slice::<Value>(&b)?["text"].as_str().unwrap_or("").to_string()
        };
        match text.trim() {
            "" => err("Não ouvi nenhuma fala nesse áudio."),
            t => Ok(t.to_string()),
        }
    }

    /// Texto para áudio: o tipo e os bytes.
    pub async fn speak(&self, text: &str) -> Result<(String, Vec<u8>)> {
        let text = text.trim();
        if self.speak.is_empty() {
            return err("Este serviço não tem voz para falar. Escolha outro em Configurações, Voz.");
        }
        if text.is_empty() || text.chars().count() > MAX_TEXT {
            return err("O texto para falar está vazio ou grande demais.");
        }
        if only_voice(&self.kind) {
            let rb = if self.kind == "fish" {
                self.post("v1/tts")?.header("model", &self.speak).json(&json!({"text": text, "reference_id": self.voice, "format": "wav"}))
            } else {
                if !self.voice.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return err("O código da voz tem algo a mais. Escolha a voz de novo em Configurações, Voz.");
                }
                // WAV de 44,1 kHz só sai nos planos mais caros; 24 kHz sai em todos.
                let path = format!("v1/text-to-speech/{}?output_format=wav_24000", self.voice);
                self.post(&path)?.json(&json!({"text": text, "model_id": self.speak, "language_code": "pt"}))
            };
            let (mime, mut b) = ok(send(rb).await?)?;
            fix_wav(&mut b);
            return if b.is_empty() { err("O serviço de voz não devolveu áudio.") } else { Ok((mime, b)) };
        }
        if gemini(&self.base_url) {
            let v = self.gemini(&self.speak, json!({
                "contents": [{"role": "user", "parts": [{"text": text}]}],
                "generationConfig": {"responseModalities": ["AUDIO"], "speechConfig": {"voiceConfig": {"voice": self.voice}}},
            })).await?;
            let d = &v["candidates"][0]["content"]["parts"][0]["inlineData"];
            let b = d["data"].as_str().and_then(|b| STANDARD.decode(b).ok()).ok_or(Error("O serviço de voz não devolveu áudio.".into()))?;
            return Ok((d["mimeType"].as_str().unwrap_or("audio/wav").into(), b));
        }
        let mut body = json!({"model": self.speak, "input": text, "response_format": "wav"});
        if !self.voice.is_empty() {
            body["voice"] = json!(self.voice);
        }
        let mut got = send(self.post("audio/speech")?.json(&body)).await?;
        if got.0 == 400 {
            // Nem toda voz sai em WAV. Sem pedir formato, vem o padrão dela.
            body.as_object_mut().unwrap().remove("response_format");
            got = send(self.post("audio/speech")?.json(&body)).await?;
        }
        let (mime, mut b) = ok(got)?;
        fix_wav(&mut b);
        if b.is_empty() {
            return err("O serviço de voz não devolveu áudio.");
        }
        Ok((mime, b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_com_tamanho_de_mentira() {
        let mut b = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0".to_vec();
        b.extend([0; 16]);
        b.extend(b"data\xff\xff\xff\xff");
        b.extend([7; 10]);
        fix_wav(&mut b);
        assert_eq!((&b[4..8], &b[40..44]), (&46u32.to_le_bytes()[..], &10u32.to_le_bytes()[..]));
        fix_wav(&mut [0; 60]);
    }

    #[test]
    fn link_da_voz_e_marcas_da_fala() {
        let code = "0123456789abcdef0123456789abcdef";
        assert_eq!(voice_code(&format!("https://fish.audio/pt/m/{code}/?x=1")), code);
        assert_eq!(unmarked("<|speaker:0|>Oi, <|speaker:1|>Emma <|".into()), "Oi, Emma <|");
    }
}
