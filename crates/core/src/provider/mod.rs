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

/// O endereço que a pessoa cola nem sempre é a base que a biblioteca espera.
/// Na Anthropic ela acrescenta `/v1/messages`; quem cadastra `.../v1` (o costume
/// dos serviços compatíveis com OpenAI) acabava em `/v1/v1/messages` e tomava 404.
/// Aqui qualquer forma comum vira a base certa, e o domínio oficial da Anthropic
/// manda no formato mesmo se o tipo foi cadastrado como compatível com OpenAI.
pub(crate) fn normalize(kind: &str, base_url: &str) -> (String, String) {
    let mut url = base_url.trim().trim_end_matches('/').to_string();
    if !url.contains("://") && !url.is_empty() {
        url = format!("https://{url}");
    }
    let host = url.split("://").nth(1).unwrap_or("").split(['/', ':', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let anthropic = kind == "anthropic" || host == "api.anthropic.com";
    // Tira query/fragmento colados por engano; a rota é montada pelo app.
    if let Some(at) = url.find(['?', '#']) {
        url.truncate(at);
    }
    url = url.trim_end_matches('/').to_string();
    if anthropic {
        loop {
            let lower = url.to_ascii_lowercase();
            let cut = ["/v1/messages", "/v1/chat/completions", "/chat/completions", "/messages", "/v1"]
                .iter()
                .find(|s| lower.ends_with(**s))
                .map(|s| url.len() - s.len());
            match cut {
                Some(at) if at > url.find("://").map(|i| i + 3).unwrap_or(0) => {
                    url.truncate(at);
                    url = url.trim_end_matches('/').to_string();
                }
                _ => break,
            }
        }
        if url.is_empty() || url == "https://" {
            url = "https://api.anthropic.com".into();
        }
        ("anthropic".into(), url)
    } else {
        for suffix in ["/chat/completions"] {
            if url.to_ascii_lowercase().ends_with(suffix) {
                url.truncate(url.len() - suffix.len());
            }
        }
        (kind.to_string(), url.trim_end_matches('/').to_string())
    }
}

pub(crate) fn route(kind: &str, base_url: &str) -> String {
    let (kind, base) = normalize(kind, base_url);
    if kind == "anthropic" {
        format!("POST {base}/v1/messages")
    } else {
        format!("POST {base}/chat/completions")
    }
}

/// Testa a conexão sem mandar mensagem: lista os modelos do provedor.
/// Devolve a rota tentada (sem a chave) para a pessoa conferir o endereço.
pub async fn test_connection(kind: &str, base_url: &str, key: &str) -> Result<String, String> {
    let (kind, base) = normalize(kind, base_url);
    let (url, route) = if kind == "anthropic" {
        (format!("{base}/v1/models"), format!("GET {base}/v1/models"))
    } else {
        (format!("{base}/models"), format!("GET {base}/models"))
    };
    let http = http_builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("Não foi possível iniciar a conexão segura: {e}"))?;
    let mut rb = http.get(&url);
    if kind == "anthropic" {
        rb = rb.header("x-api-key", key).header("anthropic-version", "2023-06-01");
    } else if !key.is_empty() {
        rb = rb.bearer_auth(key);
    }
    let resp = rb.send().await.map_err(|e| format!("Sem conexão com o provedor em {route}: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let raw = resp.text().await.unwrap_or_default();
    if status >= 400 {
        return Err(format!("{} [{status}] em {route}: {}", status_hint(status), openai::error_text(&raw)));
    }
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let n = v["data"].as_array().map(|a| a.len()).unwrap_or(0);
    Ok(if n > 0 {
        format!("Conexão funcionando em {route}. O provedor listou {n} modelo(s).")
    } else {
        format!("Conexão funcionando em {route}.")
    })
}

pub async fn turn(kind: &str, req: Request<'_>, on: Sink<'_>) -> Result<Reply, Failure> {
    let (kind, base_url) = normalize(kind, req.base_url);
    let req = Request { base_url: &base_url, ..req };
    match kind.as_str() {
        "anthropic" => claude::turn(req, on).await,
        "openai" => openai::turn(req, on).await,
        k => Err(Failure::new(format!("Tipo de provedor desconhecido: {k}"), false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endereco_anthropic_em_qualquer_forma_vira_a_mesma_rota() {
        for given in [
            "https://api.anthropic.com",
            "https://api.anthropic.com/",
            "https://api.anthropic.com/v1",
            "https://api.anthropic.com/v1/",
            "https://api.anthropic.com/v1/messages",
            "api.anthropic.com/v1",
        ] {
            assert_eq!(normalize("anthropic", given), ("anthropic".into(), "https://api.anthropic.com".into()), "{given}");
            assert_eq!(route("anthropic", given), "POST https://api.anthropic.com/v1/messages", "{given}");
        }
        // Cadastrado como compatível com OpenAI, mas o domínio é o da Anthropic.
        assert_eq!(normalize("openai", "https://api.anthropic.com/v1").0, "anthropic");
        // Gateway com prefixo próprio continua com o prefixo.
        assert_eq!(normalize("anthropic", "https://gw.exemplo.com/claude/v1").1, "https://gw.exemplo.com/claude");
        // Google e afins não mudam.
        assert_eq!(
            normalize("openai", "https://generativelanguage.googleapis.com/v1beta/openai/"),
            ("openai".into(), "https://generativelanguage.googleapis.com/v1beta/openai".into())
        );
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
