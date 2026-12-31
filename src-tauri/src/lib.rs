mod vault;

use lumna_core::{api, plugins, preview, Engine, Event, EventSink};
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

/// Entrega um arquivo do app web aberto na prévia, ou no teste.
fn site(app: tauri::AppHandle, path: String, trial: bool, out: tauri::UriSchemeResponder) {
    tauri::async_runtime::spawn_blocking(move || {
        let site = app.try_state::<Arc<Engine>>().and_then(|e| if trial { &e.trial } else { &e.site }.lock().unwrap().clone());
        let page = preview::serve(site.as_ref(), &path, trial);
        let res = tauri::http::Response::builder()
            .status(page.status)
            .header("content-type", page.mime)
            .header("cache-control", "no-store")
            // A prévia tem origem nula; sem isto os módulos dela mesma não carregam.
            .header("access-control-allow-origin", "*")
            .body(page.body);
        if let Ok(res) = res {
            out.respond(res);
        }
    });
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
        .register_asynchronous_uri_scheme_protocol("previa", |ctx, req, out| site(ctx.app_handle().clone(), req.uri().path().to_string(), false, out))
        // O mesmo app, aberto escondido para testar o que a Emma acabou de fazer.
        .register_asynchronous_uri_scheme_protocol("teste", |ctx, req, out| site(ctx.app_handle().clone(), req.uri().path().to_string(), true, out))
        // A tela de um plug-in: endereço próprio, com a política de segurança dela, sem herdar a do app.
        .register_asynchronous_uri_scheme_protocol("plugin", |ctx, req, out| {
            let app = ctx.app_handle().clone();
            let id = req.uri().path().trim_matches('/').to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let page = app.try_state::<Arc<Engine>>().map(|e| plugins::page(&e.plugins_dir, &id));
                let (status, body) = match page {
                    Some(Ok(html)) => (200, html),
                    Some(Err(e)) => (404, format!("<!doctype html><meta charset=\"utf-8\"><p>{}</p>", e.0.replace('<', "&lt;"))),
                    None => (503, String::new()),
                };
                let res = tauri::http::Response::builder()
                    .status(status)
                    .header("content-type", "text/html; charset=utf-8")
                    .header("cache-control", "no-store")
                    .body(body.into_bytes());
                if let Ok(res) = res {
                    out.respond(res);
                }
            });
        })
        // O microfone só abre no toque em Gravar. No Android o sistema ainda pergunta à pessoa.
        .on_permission_request(|_, kind| match kind {
            tauri::webview::PermissionKind::Microphone => tauri::webview::PermissionResponse::Allow,
            _ => tauri::webview::PermissionResponse::Default,
        })
        .setup(|app| {
            // No WebKitGTK a captura de áudio vem desligada.
            #[cfg(target_os = "linux")]
            if let Some(w) = app.get_webview_window("main") {
                w.with_webview(|w| {
                    use webkit2gtk::{SettingsExt, WebViewExt};
                    if let Some(s) = w.inner().settings() {
                        s.set_enable_media_stream(true);
                    }
                })?;
            }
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
