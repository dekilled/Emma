//! Qualquer serviço que siga o formato Chat Completions da OpenAI.

use super::claude::timeout_text;
use super::*;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::sync::OnceLock;

fn shown(req: &Request, media: &[String]) -> Vec<Value> {
    let text = |t: String| json!({"type": "text", "text": t});
    let mut out = vec![];
    for p in media {
        let Some(m) = req.media.get(p) else {
            out.push(text(format!("[O anexo {p} não abriu.]")));
            continue;
        };
        let url = format!("data:{};base64,{}", m.mime, m.base64);
        if m.mime != "application/pdf" {
            out.push(text(format!("Anexo {p}:")));
            out.push(json!({"type": "image_url", "image_url": {"url": url}}));
        } else if req.base_url.contains("api.openai.com") {
            out.push(text(format!("Anexo {p}:")));
            out.push(json!({"type": "file", "file": {"filename": p, "file_data": url}}));
        } else {
            out.push(text(format!("[O anexo {p} é um PDF, e por este provedor você não consegue abrir. Diga isso a ele.]")));
        }
    }
    out
}

fn google(req: &Request) -> bool {
    req.base_url.contains("googleapis.com")
}

/// O Gemini recusa a conversa se a assinatura que veio com a ferramenta não voltar igual.
/// Só volta para o mesmo serviço: outro recusaria o campo desconhecido.
fn signed(req: &Request, i: usize, raw: &Option<Value>) -> Value {
    let kept = raw.as_ref().filter(|r| r["type"] == "openai" && r["base_url"] == req.base_url).map(|r| r["extra"][i].clone()).unwrap_or_default();
    if kept.is_null() && i == 0 && google(req) {
        // Valor que o Google documenta para chamadas sem assinatura, como as gravadas antes ou por outro modelo.
        return json!({"google": {"thought_signature": "skip_thought_signature_validator"}});
    }
    kept
}

fn body(req: &Request) -> Value {
    let mut msgs = vec![json!({"role": "system", "content": req.system})];
    for m in req.messages {
        match m {
            Msg::User { blocks, media, .. } if media.is_empty() => msgs.push(json!({"role": "user", "content": blocks.join("\n\n")})),
            Msg::User { blocks, media, .. } => {
                let mut c = shown(req, media);
                c.push(json!({"type": "text", "text": blocks.join("\n\n")}));
                msgs.push(json!({"role": "user", "content": c}));
            }
            Msg::Assistant { text, calls, raw } => {
                let mut o = json!({"role": "assistant", "content": text});
                if !calls.is_empty() {
                    if text.is_empty() {
                        o["content"] = Value::Null;
                    }
                    o["tool_calls"] = calls
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            // Argumento que veio quebrado não é um objeto, e devolver assim derruba o pedido inteiro.
                            let args = if c.input.is_object() { c.input.to_string() } else { "{}".into() };
                            let mut t = json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": args}});
                            let extra = signed(req, i, raw);
                            if !extra.is_null() {
                                t["extra_content"] = extra;
                            }
                            t
                        })
                        .collect();
                }
                msgs.push(o);
            }
            Msg::Results { results } => {
                for r in results {
                    let content = if r.is_error { format!("ERRO: {}", r.content) } else { r.content.clone() };
                    msgs.push(json!({"role": "tool", "tool_call_id": r.id, "content": content}));
                }
                // Neste protocolo resultado de ferramenta é só texto; a imagem vem na mensagem seguinte.
                let media: Vec<_> = results.iter().flat_map(|r| r.media.clone()).collect();
                if !media.is_empty() {
                    msgs.push(json!({"role": "user", "content": shown(req, &media)}));
                }
            }
        }
    }
    // A OpenAI trocou o nome deste campo; os serviços compatíveis ainda usam o antigo.
    let cap = if req.base_url.contains("api.openai.com") { "max_completion_tokens" } else { "max_tokens" };
    let mut b = json!({
        "model": req.model.name,
        "messages": msgs,
        "stream": true,
        "stream_options": {"include_usage": true},
        "tools": req.tools.iter().map(|t| json!({"type": "function", "function": {
            "name": t.name, "description": t.description, "parameters": t.schema}})).collect::<Vec<_>>(),
    });
    b[cap] = json!(req.max_tokens);
    if req.model.reasoning {
        b["reasoning_effort"] = json!(req.effort);
    }
    b
}

pub(crate) fn error_text(raw: &str) -> String {
    let v: Value = serde_json::from_str(raw).unwrap_or_default();
    // O Google manda o erro dentro de uma lista.
    let v = if v.is_array() { &v[0] } else { &v };
    let e = &v["error"];
    let msg = e["message"].as_str().or(e.as_str()).or(v["message"].as_str()).or(v["detail"]["message"].as_str());
    msg.map(String::from).unwrap_or_else(|| raw.chars().take(500).collect())
}

#[derive(Default)]
struct Partial {
    index: Option<u64>,
    id: String,
    name: String,
    args: String,
    extra: Value,
}

/// Em qual ferramenta este pedaço entra. O Gemini manda várias na mesma resposta sem dizer o índice:
/// juntar todas na primeira misturaria os argumentos.
fn place(parts: &mut Vec<Partial>, tc: &Value) -> Option<usize> {
    let index = tc["index"].as_u64();
    let id = tc["id"].as_str().unwrap_or("");
    let named = tc["function"]["name"].as_str().is_some_and(|n| !n.is_empty());
    let at = match index {
        Some(_) => parts.iter().rposition(|p| p.index == index),
        None => parts.len().checked_sub(1),
    };
    // Nome de novo numa ferramenta que já tem nome, com outro id ou sem índice, é outra ferramenta.
    let at = at.filter(|&i| !named || parts[i].name.is_empty() || (index.is_some() && (id.is_empty() || id == parts[i].id)));
    if at.is_none() {
        if parts.len() > 63 {
            return None;
        }
        parts.push(Partial { index, ..Default::default() });
    }
    at.or(Some(parts.len() - 1))
}

pub(super) async fn turn(req: Request<'_>, on: Sink<'_>) -> Result<Reply, Failure> {
    static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
    let http = match HTTP.get() {
        Some(c) => c,
        None => {
            let c = http_builder()
                .build()
                .map_err(|e| Failure::new(format!("Não foi possível iniciar a conexão segura: {e}"), false))?;
            HTTP.get_or_init(|| c)
        }
    };
    let url = format!("{}/chat/completions", req.base_url.trim_end_matches('/'));
    let mut rb = http.post(url).json(&body(&req));
    if !req.key.is_empty() {
        rb = rb.bearer_auth(req.key);
    }
    let resp = match tokio::time::timeout(req.idle, rb.send()).await {
        Err(_) => return Err(Failure::new(timeout_text(req.idle), true)),
        Ok(Err(e)) => return Err(Failure::new(format!("Sem conexão com o provedor: {}", e.without_url()), true)),
        Ok(Ok(r)) => r,
    };
    let status = resp.status().as_u16();
    if status >= 400 {
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .map(Duration::from_secs);
        let raw = tokio::time::timeout(req.idle, resp.text()).await.ok().and_then(|r| r.ok()).unwrap_or_default();
        return Err(Failure {
            message: format!("{} [{status}]: {}", status_hint(status), error_text(&raw)),
            retryable: matches!(status, 408 | 429) || status >= 500,
            retry_after,
            usage: None,
        });
    }

    let in_est = estimate_tokens(chars_of(req.system, req.messages));
    let (mut text, mut parts, mut finish, mut usage) = (String::new(), Vec::<Partial>::new(), None::<String>, None::<Usage>);
    let mut out_chars = 0usize;
    let mut buf: Vec<u8> = vec![];
    let mut stream = resp.bytes_stream();
    let mut done = false;
    let fail = |msg: String, out: usize, usage: &Option<Usage>| {
        let mut f = Failure::new(msg, true);
        f.usage = Some(usage.clone().unwrap_or(Usage { input: in_est, output: estimate_tokens(out), estimated: true, ..Default::default() }));
        f
    };
    while !done {
        let chunk = match tokio::time::timeout(req.idle, stream.next()).await {
            Err(_) => return Err(fail(timeout_text(req.idle), out_chars, &usage)),
            Ok(None) => break,
            Ok(Some(Err(e))) => return Err(fail(format!("A conexão caiu no meio da resposta: {}", e.without_url()), out_chars, &usage)),
            Ok(Some(Ok(c))) => c,
        };
        buf.extend_from_slice(&chunk);
        // Processa por linha completa: um caractere acentuado pode vir partido entre pedaços.
        while let Some(nl) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=nl).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                done = true;
                break;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            if !v["error"].is_null() {
                return Err(fail(format!("O provedor interrompeu a resposta: {}", error_text(data)), out_chars, &usage));
            }
            if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                let cached = u["prompt_tokens_details"]["cached_tokens"].as_i64().unwrap_or(0);
                usage = Some(Usage {
                    input: u["prompt_tokens"].as_i64().unwrap_or(0) - cached,
                    output: u["completion_tokens"].as_i64().unwrap_or(0),
                    cache_read: cached,
                    ..Default::default()
                });
            }
            let c = &v["choices"][0];
            if let Some(f) = c["finish_reason"].as_str() {
                finish = Some(f.into());
            }
            let d = &c["delta"];
            if d["reasoning_content"].as_str().or(d["reasoning"].as_str()).is_some_and(|s| !s.is_empty()) {
                on(Delta::Thinking);
            }
            if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
                out_chars += t.len();
                text.push_str(t);
                on(Delta::Text(t));
            }
            for tc in d["tool_calls"].as_array().into_iter().flatten() {
                let Some(i) = place(&mut parts, tc) else { continue };
                let p = &mut parts[i];
                if tc["extra_content"].is_object() {
                    p.extra = tc["extra_content"].clone();
                }
                if let Some(id) = tc["id"].as_str().filter(|s| !s.is_empty()) {
                    p.id = id.into();
                }
                if let Some(n) = tc["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                    p.name = n.into();
                    on(Delta::Tool(n));
                }
                if let Some(a) = tc["function"]["arguments"].as_str() {
                    out_chars += a.len();
                    p.args.push_str(a);
                }
            }
        }
    }
    // Sem o motivo de parada, a resposta veio pela metade: não pode passar por completa.
    let Some(finish) = finish else {
        return Err(fail("A resposta terminou antes da hora.".into(), out_chars, &usage));
    };
    let usage = usage.unwrap_or(Usage { input: in_est, output: estimate_tokens(out_chars), estimated: true, ..Default::default() });
    let (mut calls, mut extra) = (Vec::<Call>::new(), vec![]);
    for (i, p) in parts.into_iter().enumerate().filter(|(_, p)| !p.name.is_empty()) {
        let args = if p.args.trim().is_empty() { "{}" } else { &p.args };
        // Argumento quebrado segue como texto; a ferramenta recusa e o modelo tenta de novo.
        let input = serde_json::from_str(args).unwrap_or_else(|_| Value::String(args.to_string()));
        // Dois ids iguais trocariam os resultados.
        let id = if p.id.is_empty() || calls.iter().any(|c| c.id == p.id) { format!("call_{i}") } else { p.id };
        calls.push(Call { id, name: p.name, input });
        extra.push(p.extra);
    }
    let raw = extra.iter().any(|e| !e.is_null()).then(|| json!({"type": "openai", "base_url": req.base_url, "extra": extra}));
    let stop = match finish.as_str() {
        "length" => Stop::MaxTokens,
        "content_filter" => Stop::Refused,
        // Alguns serviços mandam "stop" mesmo com ferramentas pedidas.
        _ if !calls.is_empty() => Stop::Tools,
        _ => Stop::End,
    };
    Ok(Reply { text, calls, raw, stop, usage, note: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erro_do_google_vem_em_lista() {
        assert_eq!(error_text(r#"[{"error": {"code": 400, "message": "Pedido ruim"}}]"#), "Pedido ruim");
    }

    #[test]
    fn pedacos_vao_para_a_ferramenta_certa() {
        let mut p = vec![];
        let mut at = |v: Value| {
            let i = place(&mut p, &v).unwrap();
            if let Some(n) = v["function"]["name"].as_str() { p[i].name = n.into(); }
            if let Some(n) = v["id"].as_str() { p[i].id = n.into(); }
            i
        };
        assert_eq!(at(json!({"index": 0, "id": "a", "function": {"name": "x"}})), 0);
        assert_eq!(at(json!({"index": 0, "function": {"arguments": "1"}})), 0);
        assert_eq!(at(json!({"index": 0, "id": "b", "function": {"name": "y"}})), 1, "índice repetido com outro id");
        assert_eq!(at(json!({"index": 0, "function": {"arguments": "1"}})), 1);
        assert_eq!(at(json!({"id": "c", "function": {"name": "x"}})), 2, "sem índice");
        assert_eq!(at(json!({"function": {"arguments": "1"}})), 2);
    }
}
