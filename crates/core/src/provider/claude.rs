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

fn call_failure(e: CallError, idle: Duration) -> Failure {
    match &e {
        CallError::Api(a) => {
            let status = a.status().as_u16();
            let id = a.request_id().map(|r| format!(" (pedido {r})")).unwrap_or_default();
            Failure {
                message: format!("{} [{status}]: {}{id}", status_hint(status), a.message().unwrap_or(a.raw_body())),
                retryable: a.is_retryable(),
                retry_after: a.retry_after(),
                usage: None,
            }
        }
        CallError::Timeout(_) => Failure::new(timeout_text(idle), true),
        CallError::Connection(_) => Failure::new(format!("Sem conexão com o provedor: {e}"), true),
        _ => Failure::new(format!("Falha ao falar com o provedor: {e}"), false),
    }
}

pub(super) fn timeout_text(idle: Duration) -> String {
    format!("O provedor ficou {} segundos sem mandar nada. Parei de esperar.", idle.as_secs())
}

fn stream_failure(e: StreamError, idle: Duration, usage: Usage) -> Failure {
    let mut f = match &e {
        StreamError::Event(ev) => {
            let mut f = Failure::new(
                format!("O provedor interrompeu a resposta: {}", ev.message().unwrap_or("sem detalhes")),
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
    let client = Client::builder()
        .api_key(req.key)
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
        client.messages().create_stream(p).accumulate().await.map_err(|e| call_failure(e, req.idle))?;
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
                return Err(stream_failure(e, req.idle, partial));
            }
        }
    }
    partial.output = estimate_tokens(out_chars);
    let msg = stream.final_message().await.map_err(|e| stream_failure(e, req.idle, partial))?;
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
