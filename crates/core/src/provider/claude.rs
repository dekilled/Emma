use super::*;
use crate::model::Usage;
use anthropic::transport::ReqwestClient;
use anthropic::types::messages::*;
use anthropic::{CallError, Client, StreamError};
use serde_json::{json, Value};
use std::sync::OnceLock;

fn http() -> Result<ReqwestClient, Failure> {
    static HTTP: OnceLock<ReqwestClient> = OnceLock::new();
    if let Some(c) = HTTP.get() {
        return Ok(c.clone());
    }
    let c = ReqwestClient::from_builder(http_builder())
        .map_err(|e| Failure::new(format!("Não foi possível iniciar a conexão segura: {e}"), false))?;
    Ok(HTTP.get_or_init(|| c).clone())
}

fn block(text: &str, cache: bool) -> ContentBlockParam {
    let b = TextBlockParam::new(text);
    if cache { b.cache_control(CacheControl::ephemeral()).into() } else { b.into() }
}

/// Cada anexo com o caminho antes, para ela saber de qual arquivo está falando.
fn shown(req: &Request, media: &[String]) -> Vec<Value> {
    let text = |t: String| json!({"type": "text", "text": t});
    media
        .iter()
        .flat_map(|p| match req.media.get(p) {
            Some(m) => {
                let kind = if m.mime == "application/pdf" { "document" } else { "image" };
                vec![text(format!("Anexo {p}:")), json!({"type": kind, "source": {"type": "base64", "media_type": m.mime, "data": m.base64}})]
            }
            None => vec![text(format!("[O anexo {p} não abriu.]"))],
        })
        .collect()
}

fn params(req: &Request) -> Result<MessageCreateParams, Failure> {
    let bad = |e: String| Failure::new(format!("Não foi possível montar o pedido: {e}"), false);
    let mut msgs: Vec<MessageParam> = vec![];
    for m in req.messages {
        match m {
            Msg::User { blocks, cache, media } => {
                let last = blocks.len().saturating_sub(1);
                let mut v: Vec<ContentBlockParam> = vec![];
                for m in shown(req, media) {
                    v.push(m.try_into().map_err(|_| bad("anexo inválido".into()))?);
                }
                v.extend(blocks.iter().enumerate().map(|(i, b)| block(b, *cache && i == last)));
                msgs.push(MessageParam::user(v));
            }
            Msg::Assistant { text, calls, raw } => match raw {
                Some(raw) if raw.get("type").and_then(|t| t.as_str()) == Some("message") => {
                    let mut message: anthropic::types::messages::Message = serde_json::from_value(raw.clone()).map_err(|e| bad(e.to_string()))?;
                    message.content.retain(|b| !matches!(b, ContentBlock::Text(t) if t.text.is_empty()));
                    msgs.push(message.into());
                }
                _ => {
                    let mut v: Vec<ContentBlockParam> = vec![];
                    if !text.trim().is_empty() {
                        v.push(block(text, false));
                    }
                    for c in calls {
                        let input = c.input.as_object().cloned().unwrap_or_default();
                        v.push(ToolUseBlockParam::builder().id(&c.id).input(input).name(&c.name).build().into());
                    }
                    if !v.is_empty() {
                        msgs.push(MessageParam::assistant(v));
                    }
                }
            },
            Msg::Results { results } => {
                let v: Vec<ContentBlockParam> = results
                    .iter()
                    .map(|r| {
                        let b = ToolResultBlockParam::new(&r.id).is_error(r.is_error);
                        if r.media.is_empty() {
                            return b.content(r.content.as_str()).into();
                        }
                        let mut c = vec![json!({"type": "text", "text": r.content})];
                        c.extend(shown(req, &r.media));
                        b.content(ToolResultBlockParamContent::from_raw(Value::Array(c))).into()
                    })
                    .collect();
                msgs.push(MessageParam::user(v));
            }
        }
    }
    let system = TextBlockParam::new(req.system).cache_control(CacheControl::ephemeral());
    let mut p = MessageCreateParams::new(req.model.name.as_str(), msgs, req.max_tokens)
        .system([system])
        // Cache do pedido inteiro: cada volta da tarefa relê o que já foi enviado a preço reduzido.
        .cache_control(CacheControl::ephemeral());
    for t in req.tools {
        let schema = ToolInputSchema::try_from(t.schema.clone()).map_err(|e| bad(e.to_string()))?;
        p = p.add_tool(Tool::new(&t.name, schema).description(&t.description).eager_input_streaming(true));
    }
    if req.model.reasoning {
        p = p
            .thinking(ThinkingConfigAdaptive::new().display(ThinkingDisplayMode::Summarized))
            .output_config(OutputConfig::new().effort(EffortLevel::from_raw(req.effort)));
    }
    Ok(p)
}

fn call_failure(e: CallError, idle: Duration, route: &str, model: &str) -> Failure {
    match &e {
        CallError::Api(a) => {
            let status = a.status().as_u16();
            let id = a.request_id().map(|r| format!(" (pedido {r})")).unwrap_or_default();
            Failure {
                message: format!("{} [{status}] em {route} (modelo {model}): {}{id}", status_hint(status), a.message().unwrap_or(a.raw_body())),
                retryable: a.is_retryable(),
                retry_after: a.retry_after(),
                usage: None,
            }
        }
        CallError::Timeout(_) => Failure::new(timeout_text(idle), true),
        CallError::Connection(_) => Failure::new(format!("Sem conexão com o provedor em {route}: {e}"), true),
        _ => Failure::new(format!("Falha ao falar com o provedor em {route} (modelo {model}): {e}"), false),
    }
}

pub(super) fn timeout_text(idle: Duration) -> String {
    format!("O provedor ficou {} segundos sem mandar nada. Parei de esperar.", idle.as_secs())
}

fn stream_failure(e: StreamError, idle: Duration, usage: Usage, route: &str) -> Failure {
    let mut f = match &e {
        StreamError::Event(ev) => {
            let mut f = Failure::new(
                format!("O provedor interrompeu a resposta em {route}: {}", ev.message().unwrap_or("sem detalhes")),
                ev.is_retryable(),
            );
            f.retry_after = ev.retry_after();
            f
        }
        StreamError::Timeout(_) => Failure::new(timeout_text(idle), true),
        StreamError::Connection(_) => Failure::new(format!("A conexão caiu no meio da resposta: {e}"), true),
        _ => Failure::new(format!("Resposta ilegível do provedor: {e}"), false),
    };
    f.usage = Some(usage);
    f
}

pub(super) async fn turn(req: Request<'_>, on: Sink<'_>) -> Result<Reply, Failure> {
    let route = super::route("anthropic", req.base_url);
    let client = Client::builder()
        // A chave da Anthropic vai em x-api-key; o api_key da biblioteca sairia
        // como Authorization: Bearer, que é o formato de token, não o da chave.
        .default_header("x-api-key", req.key)
        .base_url(req.base_url)
        .http_client(http()?)
        .timeout(req.idle)
        .read_timeout(req.idle)
        // As novas tentativas ficam no motor, que mostra cada uma na tela.
        .max_retries(0)
        .build()
        .map_err(|e| Failure::new(format!("Configuração do provedor inválida: {e}"), false))?;
    let p = params(&req)?;
    let mut stream =
        client.messages().create_stream(p).accumulate().await.map_err(|e| call_failure(e, req.idle, &route, &req.model.name))?;
    let mut partial = Usage { estimated: true, ..Default::default() };
    let mut out_chars = 0usize;
    loop {
        match stream.try_next().await {
            Ok(None) => break,
            Ok(Some(ev)) => match &ev {
                MessageStreamEvent::MessageStart(s) => {
                    let u = &s.message.usage;
                    partial.input = u.input_tokens;
                    partial.cache_read = u.cache_read_input_tokens.unwrap_or(0);
                    partial.cache_write = u.cache_creation_input_tokens.unwrap_or(0);
                }
                MessageStreamEvent::ContentBlockStart(s) => match &s.content_block {
                    ContentBlockStartEventContentBlock::ToolUse(t) => on(Delta::Tool(&t.name)),
                    ContentBlockStartEventContentBlock::Thinking(_) => on(Delta::Thinking),
                    _ => {}
                },
                MessageStreamEvent::ContentBlockDelta(d) => {
                    if let Some(t) = ev.text_delta() {
                        out_chars += t.len();
                        on(Delta::Text(t));
                    } else if let ContentBlockDelta::InputJson(j) = &d.delta {
                        out_chars += j.partial_json.len();
                    }
                }
                _ => {}
            },
            Err(e) => {
                partial.output = estimate_tokens(out_chars);
                return Err(stream_failure(e, req.idle, partial, &route));
            }
        }
    }
    partial.output = estimate_tokens(out_chars);
    let msg = stream.final_message().await.map_err(|e| stream_failure(e, req.idle, partial, &route))?;
    let u = &msg.usage;
    let usage = Usage {
        input: u.input_tokens,
        output: u.output_tokens,
        cache_read: u.cache_read_input_tokens.unwrap_or(0),
        cache_write: u.cache_creation_input_tokens.unwrap_or(0),
        estimated: false,
    };
    let (stop, note) = match &msg.stop_reason {
        Some(StopReason::ToolUse) => (Stop::Tools, None),
        Some(StopReason::MaxTokens) => (Stop::MaxTokens, None),
        Some(StopReason::EndTurn | StopReason::StopSequence) => (Stop::End, None),
        Some(StopReason::Refusal) => {
            let why = serde_json::to_value(&msg.stop_details).unwrap_or_default();
            let why = why.get("explanation").and_then(|x| x.as_str()).unwrap_or("sem explicação").to_string();
            (Stop::Refused, Some(why))
        }
        other => return Err(Failure { usage: Some(usage), ..Failure::new(format!("O provedor parou por um motivo inesperado: {other:?}"), false) }),
    };
    let calls = msg
        .tool_uses()
        .map(|t| Call {
            id: t.id.to_string(),
            name: t.name.to_string(),
            input: serde_json::to_value(&t.input).unwrap_or_default(),
        })
        .collect();
    let text = msg.text().to_string();
    let raw = serde_json::to_value(&msg).ok();
    Ok(Reply { text, calls, raw, stop, usage, note })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Model, Msg};
    use crate::tools::ToolDef;
    use std::collections::HashMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Servidor local de uma requisição só: devolve o que recebeu e responde o combinado.
    async fn serve(status: u16, content_type: &'static str, body: String) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![];
            let mut chunk = [0u8; 4096];
            loop {
                let n = sock.read(&mut chunk).await.unwrap();
                if n == 0 { break; }
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(at) = text.find("\r\n\r\n") {
                    let len: usize = text[..at].lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                        .unwrap_or(0);
                    if buf.len() >= at + 4 + len { break; }
                }
            }
            let reason = if status == 200 { "OK" } else { "Erro" };
            let resp = format!("HTTP/1.1 {status} {reason}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            sock.write_all(resp.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&buf).to_string()
        });
        (format!("http://{addr}"), handle)
    }

    fn sse(events: &[(&str, Value)]) -> String {
        events.iter().map(|(name, data)| format!("event: {name}\ndata: {data}\n\n")).collect()
    }

    fn start(model: &str) -> Value {
        json!({"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":model,"content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"cache_creation_input_tokens":2,"cache_read_input_tokens":3,"output_tokens":1}}})
    }

    async fn ask(base: &str) -> Result<Reply, Failure> {
        let model = Model { id: "m".into(), provider_id: "p".into(), name: "claude-teste".into(), price_in: 1.0, price_out: 1.0, price_cache_read: 0.0, price_cache_write: 0.0, max_output: 8000, reasoning: false };
        let msgs = vec![Msg::user("oi")];
        let media = HashMap::new();
        let tools = vec![ToolDef { name: "anotar".into(), description: "Anota".into(), schema: json!({"type":"object","properties":{"texto":{"type":"string"}},"required":["texto"]}) }];
        let req = Request { base_url: base, key: "chave-de-teste", model: &model, effort: "", system: "Você é a Emma.", messages: &msgs, media: &media, tools: &tools, max_tokens: 1000, idle: Duration::from_secs(10) };
        // Porta da Anthropic com endereço com /v1: mesmo assim tem que cair em /v1/messages, sem duplicar.
        super::super::turn("anthropic", req, &|_| {}).await
    }

    #[tokio::test]
    async fn texto_em_streaming_com_endereco_com_v1() {
        let body = sse(&[
            ("message_start", start("claude-teste")),
            ("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})),
            ("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Oi, Eric."}})),
            ("content_block_stop", json!({"type":"content_block_stop","index":0})),
            ("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":5}})),
            ("message_stop", json!({"type":"message_stop"})),
        ]);
        let (base, seen) = serve(200, "text/event-stream", body).await;
        let reply = ask(&format!("{base}/v1")).await.unwrap();
        assert_eq!(reply.text, "Oi, Eric.");
        assert_eq!(reply.usage.input, 10);
        assert_eq!(reply.usage.output, 5);
        let got = seen.await.unwrap();
        assert!(got.starts_with("POST /v1/messages "), "{got}");
        let lower = got.to_ascii_lowercase();
        assert!(lower.contains("x-api-key: chave-de-teste"), "{got}");
        assert!(lower.contains("anthropic-version:"), "{got}");
        let sent: Value = serde_json::from_str(got.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(sent["model"], "claude-teste");
        assert_eq!(sent["max_tokens"], 1000);
        assert_eq!(sent["stream"], true);
        assert!(sent["system"].to_string().contains("Você é a Emma."));
        assert_eq!(sent["tools"][0]["input_schema"]["type"], "object");
    }

    #[tokio::test]
    async fn ferramenta_vem_como_tool_use() {
        let body = sse(&[
            ("message_start", start("claude-teste")),
            ("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"anotar","input":{}}})),
            ("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"texto\":\"lembrar\"}"}})),
            ("content_block_stop", json!({"type":"content_block_stop","index":0})),
            ("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}})),
            ("message_stop", json!({"type":"message_stop"})),
        ]);
        let (base, seen) = serve(200, "text/event-stream", body).await;
        let reply = ask(&format!("{base}/v1/messages")).await.unwrap();
        assert_eq!(reply.stop, Stop::Tools);
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.calls[0].input["texto"], "lembrar");
        assert!(seen.await.unwrap().starts_with("POST /v1/messages "));
    }

    #[tokio::test]
    async fn erro_mostra_a_rota_sem_mostrar_a_chave() {
        for (status, kind) in [(401, "authentication_error"), (404, "not_found_error")] {
            let body = json!({"type":"error","error":{"type":kind,"message":"recusado no teste"}}).to_string();
            let (base, seen) = serve(status, "application/json", body).await;
            let err = ask(&format!("{base}/v1")).await.unwrap_err();
            assert!(err.message.contains(&format!("[{status}]")), "{}", err.message);
            assert!(err.message.contains(&format!("POST {base}/v1/messages")), "{}", err.message);
            assert!(err.message.contains("claude-teste"), "{}", err.message);
            assert!(!err.message.contains("chave-de-teste"), "{}", err.message);
            seen.await.unwrap();
        }
    }
}
