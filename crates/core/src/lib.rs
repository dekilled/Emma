//! Núcleo do Lumna: banco, memória, arquivos, provedores e o motor de tarefas.
//! Não conhece a tela, então roda igual no Android, no Windows, no Linux e nos testes.

pub mod api;
pub mod context;
pub mod db;
pub mod emma;
pub mod engine;
pub mod files;
pub mod gate;
pub mod git;
pub mod keys;
pub mod ledger;
pub mod library;
pub mod media;
pub mod memory;
pub mod mirror;
pub mod model;
pub mod plugins;
pub mod preview;
pub mod provider;
pub mod scene;
pub mod secrets;
pub mod tools;
pub mod truth;
pub mod voice;

pub use engine::{Engine, Event, EventSink};
pub use secrets::{MemorySecrets, SecretStore};

/// Erro já escrito em português, pronto para aparecer na tela.
#[derive(Debug, Clone)]
pub struct Error(pub String);

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error(format!("Erro no banco local: {e}"))
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(format!("Erro ao acessar o disco: {e}"))
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error(format!("Dados inválidos: {e}"))
    }
}

pub fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}
