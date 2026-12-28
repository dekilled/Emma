//! Voz: transformar o áudio dele em texto e o texto da Emma em áudio.
//! Usa um provedor já cadastrado. O áudio só passa pela memória, nunca vai para o disco.

use crate::provider::{error_text, http_builder, status_hint};
use crate::{err, Engine, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::time::Duration;

const FIELDS: [&str; 4] = ["provider_id", "hear", "speak", "voice"];
/// O maior texto que todos os serviços conhecidos aceitam de uma vez.
const MAX_TEXT: usize = 4000;

#[derive(Debug, Clone, Default)]
pub struct Voice {
    pub base_url: String,
    pub key: String,
    /// Modelo que ouve, modelo que fala e nome da voz. Vazio quando o serviço não tem.
    pub hear: String,
    pub speak: String,
    pub voice: String,
}

/// O que cada serviço conhecido usa quando a pessoa não escolhe.
fn defaults(url: &str) -> Option<[&'static str; 3]> {
    if url.contains("api.venice.ai") {
        Some(["openai/whisper-large-v3", "tts-kokoro", "pf_dora"])
    } else if gemini(url) {
        Some(["gemini-3.8-flash", "gemini-3.8-flash-tts", "Kore"])
    } else if url.contains("api.openai.com") {
        Some(["gpt-transcribe", "gpt-4o-mini-tts", "nova"])
    } else if url.contains("api.groq.com") {
        Some(["whisper-large-v3-turbo", "", ""])
    } else {
        None
    }
}
fn gemini(url: &str) -> bool {
    url.contains("generativelanguage.googleapis.com")
}

/// Escolhas guardadas, com o que vale de verdade para cada campo vazio.
pub fn state(e: &Engine) -> Result<Value> {
    let saved = |k: &str| e.db.setting(&format!("voice_{k}")).map(|v| v.unwrap_or_default());
    let [id, hear, speak, voice] = [saved(FIELDS[0])?, saved(FIELDS[1])?, saved(FIELDS[2])?, saved(FIELDS[3])?];
    let all: Vec<_> = e.db.providers()?.into_iter().filter(|p| p.kind == "openai").collect();
    let has_key = |id: &str| e.secrets.get(id).map(|k| k.is_some()).unwrap_or(false);
    // Sem escolha, o primeiro serviço que ouve e fala e já tem chave.
    let using = match id.as_str() {
        "" => all.iter().find(|p| has_key(&p.id) && defaults(&p.base_url).is_some_and(|d| !d[1].is_empty())),
        id => all.iter().find(|p| p.id == id),
    };
    let base = using.and_then(|p| defaults(&p.base_url)).unwrap_or(["", "", ""]);
    let or = |v: &str, d: &str| if v.is_empty() { d.to_string() } else { v.to_string() };
    let on = using.is_some();
    let now = [or(&hear, base[0]), or(&speak, base[1]), or(&voice, base[2])];
    Ok(json!({
        "provider_id": id, "hear": hear, "speak": speak, "voice": voice,
        "using": using.map(|p| json!({"id": p.id, "name": p.name})),
        "now": {"hear": now[0], "speak": now[1], "voice": now[2]},
        "can_hear": on && !now[0].is_empty(), "can_speak": on && !now[1].is_empty(),
    }))
}

pub fn save(e: &Engine, a: &Value) -> Result<()> {
    for k in FIELDS {
        e.db.set_setting(&format!("voice_{k}"), a[k].as_str().unwrap_or("").trim())?;
    }
    Ok(())
}

/// O serviço escolhido, pronto para usar.
pub fn pick(e: &Engine) -> Result<Voice> {
    let s = state(e)?;
    let Some(id) = s["using"]["id"].as_str() else {
        return err("Falta um serviço de voz. Cadastre Venice, Gemini ou OpenAI e escolha em Configurações, Voz.");
    };
    let now = |k: &str| s["now"][k].as_str().unwrap_or("").to_string();
    Ok(Voice {
        base_url: e.db.provider(id)?.base_url,
        key: e.secrets.get(id)?.unwrap_or_default(),
        hear: now("hear"),
        speak: now("speak"),
        voice: now("voice"),
    })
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
        let rb = http()?.post(self.url(path));
        Ok(if self.key.is_empty() { rb } else { rb.bearer_auth(&self.key) })
    }

    /// WAV para texto.
    pub async fn hear(&self, wav: Vec<u8>) -> Result<String> {
        if self.hear.is_empty() {
            return err("Este serviço de voz não ouve áudio. Escolha outro em Configurações, Voz.");
        }
        let text = if gemini(&self.base_url) {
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
        let (mime, b) = ok(got)?;
        if b.is_empty() {
            return err("O serviço de voz não devolveu áudio.");
        }
        Ok((mime, b))
    }
}
