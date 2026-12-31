use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    /// "anthropic" ou "openai" (qualquer serviço compatível).
    pub kind: String,
    pub base_url: String,
}

/// Preços em dólar por milhão de tokens.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub price_in: f64,
    pub price_out: f64,
    pub price_cache_read: f64,
    pub price_cache_write: f64,
    pub max_output: i64,
    /// O modelo aceita controle de esforço e raciocínio adaptativo.
    pub reasoning: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub key: String,
    pub name: String,
    pub persona: String,
    pub model_id: Option<String>,
    pub effort: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub folder: String,
    /// "projeto", ou "chat" para uma conversa solta da área Chat.
    #[serde(default = "project_kind")]
    pub kind: String,
    /// "As memórias deste workspace não saem daqui."
    #[serde(default)]
    pub closed: bool,
    pub updated_at: String,
}
fn project_kind() -> String {
    "projeto".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub profile_id: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub task_id: Option<String>,
    pub role: String,
    pub text: String,
    pub created_at: String,
}

/// Estados: running, done, failed, stopped, interrupted, paused_budget.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub conversation_id: String,
    pub project_id: String,
    pub parent_id: Option<String>,
    pub profile_id: String,
    pub model_id: String,
    pub request: String,
    /// chat, projetos ou code: muda como ela entrega, nunca o que ela pode fazer.
    pub area: String,
    pub status: String,
    pub error: Option<String>,
    /// Aviso do próprio app quando a resposta não bate com o que foi feito.
    pub warning: Option<String>,
    pub limit_usd: f64,
    pub cost_usd: f64,
    pub created_at: String,
}

/// Recibo do que o app executou de verdade.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub task_id: String,
    pub tool: String,
    pub target: String,
    pub ok: bool,
    pub detail: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Memory {
    pub work_instructions: String,
    pub status: String,
    pub where_stopped: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryItem {
    pub id: String,
    pub project_id: String,
    pub text: String,
    pub done: bool,
}

/// Ficha da base de dados do projeto: personagem, lugar, regra, decisão técnica...
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub project_id: String,
    /// História a que pertence. Vazio vale para o projeto inteiro.
    #[serde(default)]
    pub story: String,
    pub kind: String,
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallResult {
    pub id: String,
    pub content: String,
    pub is_error: bool,
    #[serde(default)]
    pub media: Vec<String>,
}

/// Mensagem neutra entre provedores. Dentro de uma tarefa a lista só cresce:
/// nada já enviado é editado, o que mantém o cache e o raciocínio válidos.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Msg {
    User {
        blocks: Vec<String>,
        #[serde(default)]
        cache: bool,
        /// Imagens e PDFs que vão junto, pelo caminho na pasta do projeto.
        #[serde(default)]
        media: Vec<String>,
    },
    Assistant {
        text: String,
        calls: Vec<Call>,
        /// Resposta original do provedor, devolvida sem mudanças na mesma tarefa.
        #[serde(default)]
        raw: Option<Value>,
    },
    Results {
        results: Vec<CallResult>,
    },
}

impl Msg {
    pub fn user(text: impl Into<String>) -> Self {
        Msg::User { blocks: vec![text.into()], cache: false, media: vec![] }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    /// Verdadeiro quando o provedor não informou os números e o app estimou.
    pub estimated: bool,
}

impl Model {
    pub fn cost(&self, u: &Usage) -> f64 {
        // O Haiku 5.5 cobra 5x acima de 100 mil tokens de entrada.
        let total_in = u.input + u.cache_read + u.cache_write;
        let tier = if self.name == "claude-haiku-5-5" && total_in > 100_000 { 5.0 } else { 1.0 };
        tier * (u.input as f64 * self.price_in
            + u.output as f64 * self.price_out
            + u.cache_read as f64 * self.price_cache_read
            + u.cache_write as f64 * self.price_cache_write)
            / 1_000_000.0
    }
}
