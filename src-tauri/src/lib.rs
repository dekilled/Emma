mod vault;

use lumna_core::{api, Engine, Event, EventSink};
use serde_json::Value;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

struct Bridge(AppHandle);

impl EventSink for Bridge {
    fn emit(&self, e: Event) {
        let _ = self.0.emit("lumna", e);
    }
}

#[tauri::command]
async fn lumna(engine: State<'_, Arc<Engine>>, cmd: String, args: Value) -> Result<Value, String> {
    let e = engine.inner().clone();
    // Disco, banco e cofre podem demorar; fora da linha da tela.
    tauri::async_runtime::spawn_blocking(move || api::dispatch(&e, &cmd, &args).map_err(|e| e.0))
        .await
        .map_err(|e| format!("Erro interno do app: {e}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // Dois apps abertos no mesmo banco se atrapalhariam; o segundo só traz o primeiro à frente.
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }));
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            // No Android a pasta do app é a única sempre liberada; no PC os projetos ficam à vista.
            let projects = if cfg!(mobile) {
                data.join("projetos")
            } else {
                app.path().document_dir().or_else(|_| app.path().home_dir())?.join("Lumna")
            };
            let engine = Engine::new(
                &data.join("lumna.db"),
                projects,
                Box::new(vault::Vault::open()),
                Box::new(Bridge(app.handle().clone())),
                tauri::async_runtime::handle().inner().clone(),
            )?;
            app.manage(engine);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![lumna])
        .run(tauri::generate_context!())
        .expect("falha ao iniciar o Lumna");
}
