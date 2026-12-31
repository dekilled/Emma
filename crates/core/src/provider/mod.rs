//! Contrato comum dos provedores. Para somar outro (Venice, por exemplo), basta um cadastro
//! do tipo "openai" na tela ou um módulo novo aqui, sem mexer no motor.

mod claude;
mod openai;
pub(crate) use openai::error_text;

use crate::media::Media;
use crate::model::*;
use crate::tools::ToolDef;
use std::collections::HashMap;
use std::time::Duration;

pub struct Request<'a> {
    pub base_url: &'a str,
    pub key: &'a str,
    pub model: &'a Model,
    pub effort: &'a str,
    pub system: &'a str,
    pub messages: &'a [Msg],
    /// Conteúdo das imagens e PDFs citados nas mensagens. O que não está aqui não abriu.
    pub media: &'a HashMap<String, Media>,
    pub tools: &'a [ToolDef],
    pub max_tokens: i64,
    /// Tempo máximo sem chegar nenhum dado.
    pub idle: Duration,
}

pub enum Delta<'a> {
    Text(&'a str),
    Thinking,
    /// O modelo está preparando uma chamada de ferramenta.
    Tool(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    End,
    Tools,
    MaxTokens,
    Refused,
}

#[derive(Debug)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    pub raw: Option<serde_json::Value>,
    pub stop: Stop,
    pub usage: Usage,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Failure {
    pub message: String,
    pub retryable: bool,
    pub retry_after: Option<Duration>,
    /// Consumo até a falha, quando algo já tinha sido gerado.
    pub usage: Option<Usage>,
}

impl Failure {
    fn new(message: impl Into<String>, retryable: bool) -> Self {
        Failure { message: message.into(), retryable, retry_after: None, usage: None }
    }
}

pub type Sink<'a> = &'a (dyn Fn(Delta) + Send + Sync);

pub async fn turn(kind: &str, req: Request<'_>, on: Sink<'_>) -> Result<Reply, Failure> {
    match kind {
        "anthropic" => claude::turn(req, on).await,
        "openai" => openai::turn(req, on).await,
        k => Err(Failure::new(format!("Tipo de provedor desconhecido: {k}"), false)),
    }
}

/// Estimativa simples para quando o provedor não informa os números.
pub fn estimate_tokens(chars: usize) -> i64 {
    (chars as f64 / 3.0).ceil() as i64
}

/// Peso de imagens e PDFs em caracteres, para prever o gasto antes da primeira resposta.
fn weight(media: &[String]) -> usize {
    media.iter().map(|p| if p.to_lowercase().ends_with(".pdf") { 60_000 } else { 7_500 }).sum()
}

pub fn chars_of(system: &str, messages: &[Msg]) -> usize {
    system.len()
        + messages
            .iter()
            .map(|m| match m {
                Msg::User { blocks, media, .. } => blocks.iter().map(String::len).sum::<usize>() + weight(media),
                Msg::Assistant { text, calls, .. } => {
                    text.len() + calls.iter().map(|c| c.input.to_string().len()).sum::<usize>()
                }
                Msg::Results { results } => results.iter().map(|r| r.content.len() + weight(&r.media)).sum(),
            })
            .sum::<usize>()
}

pub(crate) fn status_hint(status: u16) -> &'static str {
    match status {
        400 | 422 => "O provedor não aceitou o pedido",
        401 | 403 => "Chave recusada ou sem permissão. Confira a chave nas configurações",
        402 => "Sem saldo no provedor",
        404 => "Endereço ou modelo não encontrado. Confira nas configurações",
        413 => "A conversa ficou grande demais para o provedor",
        429 => "Limite de uso do provedor atingido",
        529 | 503 => "Provedor sobrecarregado",
        s if s >= 500 => "Erro interno do provedor",
        _ => "O provedor devolveu um erro",
    }
}

pub(crate) fn http_builder() -> reqwest::ClientBuilder {
    let b = reqwest::Client::builder().connect_timeout(Duration::from_secs(15));
    // No Android o verificador do sistema exige código Java; aqui usamos as raízes embutidas.
    #[cfg(target_os = "android")]
    let b = b.tls_certs_only(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|c| reqwest::Certificate::from_der(c.as_ref()).ok()),
    );
    b
}
