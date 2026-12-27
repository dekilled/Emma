//! Chaves de API no cofre de cada sistema: Gerenciador de Credenciais no Windows,
//! Secret Service (GNOME Keyring, KWallet) no Linux e Keystore no Android.

use keyring_core::{CredentialStore, Entry, Error as KeyError};
use lumna_core::{Error, Result, SecretStore};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const SERVICE: &str = "app.lumna.harness";

pub struct Vault {
    store: std::result::Result<Arc<CredentialStore>, String>,
    /// Chaves já lidas nesta sessão; é também o plano B quando não há cofre.
    session: Mutex<HashMap<String, String>>,
}

fn system_store() -> std::result::Result<Arc<CredentialStore>, String> {
    #[cfg(target_os = "linux")]
    let s = dbus_secret_service_keyring_store::Store::new();
    #[cfg(target_os = "windows")]
    let s = windows_native_keyring_store::Store::new();
    #[cfg(target_os = "android")]
    let s = android_native_keyring_store::Store::new();
    match s {
        Ok(s) => Ok(s),
        Err(e) => Err(e.to_string()),
    }
}

impl Vault {
    pub fn open() -> Self {
        Vault { store: system_store(), session: Default::default() }
    }
    fn entry(&self, id: &str) -> Option<Result<Entry>> {
        let s = self.store.as_ref().ok()?;
        Some(Entry::new_in_store(s, SERVICE, id).map_err(problem))
    }
}

fn problem(e: KeyError) -> Error {
    Error(format!("O cofre de chaves do sistema não respondeu: {e}"))
}

impl SecretStore for Vault {
    fn set(&self, id: &str, value: &str) -> Result<()> {
        if let Some(e) = self.entry(id) {
            e?.set_password(value).map_err(problem)?;
        }
        self.session.lock().unwrap().insert(id.into(), value.into());
        Ok(())
    }
    fn get(&self, id: &str) -> Result<Option<String>> {
        if let Some(v) = self.session.lock().unwrap().get(id) {
            return Ok(Some(v.clone()));
        }
        let Some(e) = self.entry(id) else { return Ok(None) };
        match e?.get_password() {
            Ok(v) => {
                self.session.lock().unwrap().insert(id.into(), v.clone());
                Ok(Some(v))
            }
            Err(KeyError::NoEntry) => Ok(None),
            Err(e) => Err(problem(e)),
        }
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.session.lock().unwrap().remove(id);
        match self.entry(id) {
            None => Ok(()),
            Some(e) => match e?.delete_credential() {
                Ok(()) | Err(KeyError::NoEntry) => Ok(()),
                Err(e) => Err(problem(e)),
            },
        }
    }
    fn persistent(&self) -> bool {
        self.store.is_ok()
    }
    fn describe(&self) -> String {
        match &self.store {
            Ok(_) if cfg!(target_os = "windows") => "Chaves guardadas no Gerenciador de Credenciais do Windows.".into(),
            Ok(_) if cfg!(target_os = "android") => "Chaves cifradas pelo Keystore do Android.".into(),
            Ok(_) => "Chaves guardadas no cofre do sistema.".into(),
            Err(e) => format!("Nenhum cofre do sistema encontrado, então a chave vale só até fechar o app. No Linux, instale o gnome-keyring ou o KWallet. Detalhe: {e}"),
        }
    }
}
