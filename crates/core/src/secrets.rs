use crate::Result;
use std::collections::HashMap;
use std::sync::Mutex;

/// Onde as chaves de API ficam. O app usa o cofre do sistema; os testes, a memória.
pub trait SecretStore: Send + Sync {
    fn set(&self, id: &str, value: &str) -> Result<()>;
    fn get(&self, id: &str) -> Result<Option<String>>;
    fn delete(&self, id: &str) -> Result<()>;
    /// `false` quando a chave só dura até o app fechar.
    fn persistent(&self) -> bool;
    fn describe(&self) -> String;
}

#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn set(&self, id: &str, value: &str) -> Result<()> {
        self.0.lock().unwrap().insert(id.into(), value.into());
        Ok(())
    }
    fn get(&self, id: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(id).cloned())
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.0.lock().unwrap().remove(id);
        Ok(())
    }
    fn persistent(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        "Nenhum cofre do sistema encontrado. A chave vale só até fechar o app.".into()
    }
}
