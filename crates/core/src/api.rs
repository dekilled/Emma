//! Porta única entre a tela e o núcleo.

use crate::db::new_id;
use crate::engine::Start;
use crate::model::*;
use crate::{emma, err, files, git, keys, library, media, memory, mirror, plugins, preview, provider, voice, Engine, Error, Result};
use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::sync::Arc;

fn s<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str().ok_or_else(|| Error(format!("Falta o campo {k}.")))
}
fn de<T: DeserializeOwned>(v: &Value) -> Result<T> {
    Ok(serde_json::from_value(v.clone())?)
}

pub fn dispatch(e: &Arc<Engine>, cmd: &str, a: &Value) -> Result<Value> {
    let db = &e.db;
    Ok(match cmd {
        "boot" => {
            let mut providers = vec![];
            for p in db.providers()? {
                let mut v = serde_json::to_value(&p)?;
                // A chave nunca volta para a tela, só a informação de que existe.
                v["has_key"] = json!(e.secrets.get(&p.id)?.is_some());
                providers.push(v);
            }
            json!({
                "projects": db.projects()?, "stats": db.project_stats()?.into_iter().map(|(id, messages, media)| (id, json!({"messages": messages, "media": media}))).collect::<std::collections::HashMap<_, _>>(), "activity": db.activity()?.into_iter().collect::<std::collections::HashMap<_, _>>(), "providers": providers, "models": db.models()?, "profiles": db.profiles()?,
                "task_limit_usd": db.task_limit(), "idle_secs": db.idle_secs(),
                "month_usd": db.spending("")?.2, "voice": voice::state(e)?, "emma": emma::state(db)?,
                "vault": {"persistent": e.secrets.persistent(), "text": e.secrets.describe()},
            })
        }
        "project_create" => {
            let mut p = e.create_project(s(a, "name")?, a["instructions"].as_str().unwrap_or(""), a["folder"].as_str())?;
            if let Some(kind) = a["kind"].as_str().filter(|_| p.kind != "chat") {
                p = e.move_project(&p.id, kind)?;
            }
            match a["closed"].as_bool() {
                Some(c) => json!(db.set_closed(&p.id, c)?),
                None => json!(p),
            }
        }
        "general_memory" => json!(db.memory_items(memory::GENERAL)?),
        "workspaces" => json!(e.workspaces()?),
        "chat_create" => {
            let (project, conversation) = e.create_chat(s(a, "title")?)?;
            json!({"project": project, "conversation": conversation})
        }
        "library" => json!(library::list(e)?),
        "plugins_list" => json!(plugins::list(&e.plugins_dir)?),
        "plugin_checker" => {
            e.checker.store(a["on"].as_bool().unwrap_or(false), std::sync::atomic::Ordering::Relaxed);
            Value::Null
        }
        "plugin_checked" => {
            // Sem relatório, a tela não conseguiu testar, e isso não é defeito.
            let report = if a["report"].is_null() { None } else { Some(de(&a["report"])?) };
            e.plugin_checked(s(a, "token")?, report);
            Value::Null
        }
        "plugin_create" => {
            let m: plugins::Manifest = de(&a["manifest"])?;
            json!(plugins::create(&e.plugins_dir, &m, a["html"].as_str().unwrap_or(""))?)
        }
        "plugin_update" => {
            let m: Option<plugins::Manifest> = if a.get("manifest").is_some_and(|v| !v.is_null()) { Some(de(&a["manifest"])?) } else { None };
            json!(plugins::update(&e.plugins_dir, s(a, "id")?, m.as_ref(), a["html"].as_str())?)
        }
        "plugin_delete" => {
            plugins::delete(&e.plugins_dir, s(a, "id")?)?;
            Value::Null
        }
        "plugin_set_enabled" => json!(plugins::set_enabled(&e.plugins_dir, s(a, "id")?, a["enabled"].as_bool().unwrap_or(true))?),
        "plugin_set_settings" => json!(plugins::set_settings(&e.plugins_dir, s(a, "id")?, &a["settings"])?),
        "plugin_bridge" => plugins::bridge(&e.plugins_dir, s(a, "id")?, s(a, "method")?, &a["params"])?,
        "plugin_ask" => json!(e.plugin_ask(s(a, "id")?, s(a, "text")?, a["about"].as_str().unwrap_or(""), a["spoken"].as_bool().unwrap_or(false))?),
        "plugin_voice" => {
            plugins::allowed(&e.plugins_dir, s(a, "id")?, "voice")?;
            let v = voice::state(e)?;
            json!({"hear": v["can_hear"], "speak": v["can_speak"]})
        }
        "plugin_export" => plugins::package(&e.plugins_dir, s(a, "id")?)?,
        "plugin_import" => json!(plugins::import_package(&e.plugins_dir, &a["package"])?),
        "git_state" => {
            let pid = s(a, "project_id")?;
            let mut state = e.git(pid, git::state)?;
            if state["remote"].is_object() {
                state["remote"]["has_token"] = json!(e.git_has_token(pid));
            }
            state
        }
        "git_start" => {
            e.git(s(a, "project_id")?, git::ensure)?;
            Value::Null
        }
        "git_connect" => {
            let pid = s(a, "project_id")?;
            let token = a["token"].as_str().unwrap_or("");
            let cred = e.git_credential(pid, a["username"].as_str().unwrap_or(""), token)?;
            let state = e.git(pid, |r| git::connect(r, s(a, "url")?, a["branch"].as_str().unwrap_or(""), &cred))?;
            e.git_save_token(pid, token)?;
            state
        }
        "git_fetch" | "git_pull" | "git_push" => {
            let pid = s(a, "project_id")?;
            let token = a["token"].as_str().unwrap_or("");
            let cred = e.git_credential(pid, a["username"].as_str().unwrap_or(""), token)?;
            let state = e.git(pid, |r| match cmd {
                "git_fetch" => git::fetch(r, &cred),
                "git_pull" => git::pull(r, &cred),
                _ => git::push(r, &cred),
            })?;
            e.git_save_token(pid, token)?;
            // Depois de puxar, memória e fichas que vieram do remoto entram no banco.
            if cmd == "git_pull" {
                e.sync(pid)?;
            }
            state
        }
        "git_disconnect" => {
            let pid = s(a, "project_id")?;
            let state = e.git(pid, git::disconnect)?;
            e.git_forget_token(pid)?;
            state
        }
        "git_clone" => json!(e.clone_project(
            a["name"].as_str().unwrap_or(""),
            s(a, "url")?,
            a["branch"].as_str().unwrap_or(""),
            a["username"].as_str().unwrap_or(""),
            a["token"].as_str().unwrap_or(""),
            a["kind"].as_str().unwrap_or("code"),
        )?),
        "git_diff" => json!(e.git(s(a, "project_id")?, |r| git::diff(r, a["id"].as_str().unwrap_or("")))?),
        "git_commit" => json!(e.git(s(a, "project_id")?, |r| git::commit(r, None, s(a, "title")?, ""))?),
        "project_update" => {
            let p = db.project(s(a, "id")?)?;
            db.save_project(&p.id, s(a, "name")?, s(a, "instructions")?, &p.folder)?;
            json!(db.set_closed(&p.id, a["closed"].as_bool().unwrap_or(p.closed))?)
        }
        "project_move" => json!(e.move_project(s(a, "id")?, s(a, "kind")?)?),
        // Só tira da lista. A pasta e os arquivos continuam no aparelho.
        "project_delete" => {
            db.soft_delete("projects", s(a, "id")?)?;
            Value::Null
        }
        "project_open" => {
            let id = s(a, "id")?;
            let sync_error = e.sync(id).err().map(|e| e.0);
            let (project, total, month) = db.spending(id)?;
            json!({
                "conversations": db.conversations(id)?, "memory": db.memory(id)?, "items": db.memory_items(id)?,
                "code_memory": db.memory(&memory::key(id, "code"))?, "code_items": db.memory_items(&memory::key(id, "code"))?,
                "records": db.records(id)?, "base_files": db.base_files(id)?, "tasks": db.tasks(id, 50)?,
                "sync_error": sync_error, "folder": db.project(id)?.folder,
                "dirs": e.root(id).map(|r| files::dirs(&r)).unwrap_or_default(),
                "files": e.root(id).and_then(|r| files::list(&r)).unwrap_or_default(),
                "spending": {"project": project, "total": total, "month": month},
            })
        }
        "conversation_create" => {
            let profile = db.profiles()?.into_iter().next().ok_or(Error("Nenhuma especialidade cadastrada.".into()))?;
            let pid = a["profile_id"].as_str().unwrap_or(&profile.id);
            json!(db.save_conversation(&new_id(), s(a, "project_id")?, "", pid)?)
        }
        "conversation_rename" => {
            let c = db.conversation(s(a, "id")?)?;
            json!(db.save_conversation(&c.id, &c.project_id, s(a, "title")?, &c.profile_id)?)
        }
        "conversation_delete" => {
            let id = s(a, "id")?;
            for t in db.conversation_tasks(id)?.iter().filter(|t| matches!(t.status.as_str(), "running" | "queued")) {
                e.stop(&t.id);
            }
            db.soft_delete("conversations", id)?;
            Value::Null
        }
        "conversation_open" => {
            let id = s(a, "id")?;
            let tasks = db.conversation_tasks(id)?;
            let mut actions = vec![];
            for t in &tasks {
                actions.extend(db.actions(&t.id)?);
            }
            json!({"messages": db.messages(id)?, "tasks": tasks, "actions": actions})
        }
        "send" => json!(e.start(Start {
            conversation_id: s(a, "conversation_id")?,
            text: s(a, "text")?,
            files: &a["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).collect::<Vec<_>>(),
            profile_id: s(a, "profile_id")?,
        })?),
        "task_stop" => {
            e.stop(s(a, "id")?);
            Value::Null
        }
        "task_resume" => json!(e.resume(s(a, "id")?, a["extra_usd"].as_f64().unwrap_or(0.0))?),
        "memory_save" => {
            db.save_memory(s(a, "project_id")?, &de(&a["memory"])?)?;
            Value::Null
        }
        "memory_item_save" => {
            let mut i: MemoryItem = de(&a["item"])?;
            if i.id.is_empty() {
                i.id = new_id();
            }
            db.save_memory_item(&i)?;
            json!(i)
        }
        "record_save" => {
            let mut r: Record = de(&a["record"])?;
            if r.name.trim().is_empty() {
                return err("A ficha precisa de um nome.");
            }
            if r.id.is_empty() {
                r.id = new_id();
            }
            db.save_record(&r)?;
            json!(r)
        }
        "delete" => {
            let t = s(a, "table")?;
            if !["memory_items", "records", "providers", "models", "profiles"].contains(&t) {
                return err("Exclusão não permitida.");
            }
            let id = s(a, "id")?;
            if t == "profiles" && db.profiles()?.len() < 2 {
                return err("A Emma precisa de pelo menos uma especialidade.");
            }
            if t == "providers" {
                e.secrets.delete(id)?;
            }
            db.soft_delete(t, id)?;
            Value::Null
        }
        "file_read" => json!(files::read_text(&e.root(s(a, "project_id")?)?, s(a, "path")?)?),
        "file_write" => {
            json!(files::write_bytes(&e.root(s(a, "project_id")?)?, s(a, "path")?, s(a, "content")?.as_bytes())?)
        }
        "preview_open" => {
            let (site, name) = preview::open(&e.root(s(a, "project_id")?)?, s(a, "path")?)?;
            *e.site.lock().unwrap() = Some(site);
            json!(name)
        }
        "preview_save" => {
            preview::save(&e.root(s(a, "project_id")?)?, &a["data"])?;
            Value::Null
        }
        "file_mkdir" => json!(files::make_dir(&e.root(s(a, "project_id")?)?, s(a, "path")?)?),
        "file_create" => {
            let (root, path) = (e.root(s(a, "project_id")?)?, s(a, "path")?);
            if files::resolve(&root, path)?.exists() {
                return err(format!("Já existe \"{path}\"."));
            }
            json!(files::write_bytes(&root, path, b"")?)
        }
        "file_move" => {
            let (pid, from, to) = (s(a, "project_id")?, s(a, "from")?, s(a, "to")?);
            if from.eq_ignore_ascii_case(mirror::MEMORY_FILE) || from.eq_ignore_ascii_case(mirror::CODE_FILE) {
                return err("O arquivo de memória fica sempre neste lugar, para a Emma encontrar.");
            }
            files::rename(&e.root(pid)?, from, to)?;
            // O alfinete acompanha o arquivo, ou todos os arquivos de uma pasta movida.
            for b in db.base_files(pid)? {
                let rest = if b == from { Some("") } else { b.strip_prefix(&format!("{from}/")) };
                if let Some(rest) = rest {
                    let new = if rest.is_empty() { to.to_string() } else { format!("{to}/{rest}") };
                    db.set_base_file(pid, &b, false)?;
                    db.set_base_file(pid, &new, true)?;
                }
            }
            Value::Null
        }
        "file_delete" => {
            let (pid, path) = (s(a, "project_id")?, s(a, "path")?);
            // Primeiro a pasta em dia com o banco, para não apagar a ficha errada.
            e.sync(pid)?;
            mirror::forget(db, pid, path)?;
            files::trash(&e.root(pid)?, path)?;
            Value::Null
        }
        "project_import" => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(s(a, "base64")?)
                .map_err(|_| Error("Arquivo inválido.".into()))?;
            let p = e.import_project(s(a, "name")?, &bytes)?;
            json!(match a["kind"].as_str() {
                Some(kind) if p.kind != "chat" => e.move_project(&p.id, kind)?,
                _ => p,
            })
        }
        "storage_use" => {
            e.use_dir(std::path::Path::new(s(a, "dir")?))?;
            Value::Null
        }
        "file_import" => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(s(a, "base64")?)
                .map_err(|_| Error("Arquivo inválido.".into()))?;
            json!(e.import_file(s(a, "project_id")?, s(a, "path")?, &bytes)?)
        }
        "attach" => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(s(a, "base64")?)
                .map_err(|_| Error("Arquivo inválido.".into()))?;
            json!(media::attach(&e.root(s(a, "project_id")?)?, s(a, "name")?, &bytes)?)
        }
        "image" => {
            let side = a["side"].as_u64().unwrap_or(1600).clamp(64, 4096) as u32;
            let m = media::load(&e.root(s(a, "project_id")?)?, s(a, "path")?, side)?;
            if m.mime == "application/pdf" {
                return err("O Lumna ainda não mostra PDF na tela. A Emma consegue ler.");
            }
            json!(format!("data:{};base64,{}", m.mime, m.base64))
        }
        "hear" => {
            let wav = base64::engine::general_purpose::STANDARD.decode(s(a, "base64")?).map_err(|_| Error("Áudio inválido.".into()))?;
            json!(e.rt.block_on(voice::pick(e, "listening")?.hear(wav))?)
        }
        "speak" => {
            let (mime, audio) = e.rt.block_on(voice::pick(e, "using")?.speak(s(a, "text")?))?;
            json!({"mime": mime, "base64": base64::engine::general_purpose::STANDARD.encode(audio)})
        }
        "voice_list" => e.rt.block_on(voice::list(e, s(a, "provider_id")?))?,
        "voice_save" => {
            voice::save(e, a)?;
            Value::Null
        }
        "file_base" => {
            db.set_base_file(s(a, "project_id")?, s(a, "path")?, a["on"].as_bool().unwrap_or(false))?;
            Value::Null
        }
        "project_export" => {
            e.sync(s(a, "id")?)?;
            // `clean` leva só o que foi feito, sem memória, fichas e retrato do app.
            let z = files::export_zip(&e.root(s(a, "id")?)?, a["clean"] == true)?;
            json!(base64::engine::general_purpose::STANDARD.encode(z))
        }
        "provider_save" => {
            let mut p: Provider = de(&a["provider"])?;
            // Endereço da Anthropic colado com /v1 (ou /v1/messages) vira a base certa,
            // senão a biblioteca monta /v1/v1/messages e o provedor responde 404.
            (p.kind, p.base_url) = provider::normalize(&p.kind, &p.base_url);
            if p.name.trim().is_empty() || !(p.base_url.starts_with("https://") || p.base_url.starts_with("http://")) {
                return err("Preencha o nome e um endereço que comece com https:// ou http://.");
            }
            if p.id.is_empty() {
                p.id = new_id();
            }
            // Trocar o endereço sem trocar a chave mandaria a chave antiga para outro lugar.
            let key = a["key"].as_str().map(str::trim).filter(|k| !k.is_empty());
            if let Ok(old) = db.provider(&p.id) {
                if old.base_url != p.base_url && key.is_none() && e.secrets.get(&p.id)?.is_some() {
                    return err("O endereço mudou. Digite a chave de novo para confirmar que ela vai para lá.");
                }
            }
            if let Some(k) = key {
                e.secrets.set(&p.id, k)?;
            }
            db.save_provider(&p)?;
            json!(p)
        }
        "provider_test" => {
            let mut p: Provider = de(&a["provider"])?;
            (p.kind, p.base_url) = provider::normalize(&p.kind, &p.base_url);
            if !(p.base_url.starts_with("https://") || p.base_url.starts_with("http://")) {
                return err("Preencha o endereço da API para testar.");
            }
            let typed = a["key"].as_str().map(str::trim).filter(|k| !k.is_empty());
            let key = match typed {
                Some(k) => k.to_string(),
                None if !p.id.is_empty() => {
                    // A chave guardada só vai para o endereço já salvo.
                    if let Ok(old) = db.provider(&p.id) {
                        if provider::normalize(&old.kind, &old.base_url).1 != p.base_url {
                            return err("O endereço mudou. Digite a chave de novo para testar nele.");
                        }
                    }
                    e.secrets.get(&p.id)?.unwrap_or_default()
                }
                None => String::new(),
            };
            if key.is_empty() && p.kind == "anthropic" {
                return err("Cole a chave de API para testar a conexão.");
            }
            json!({"message": e.rt.block_on(provider::test_connection(&p.kind, &p.base_url, &key)).map_err(Error)?})
        }
        "providers_import" => keys::import(e, s(a, "text")?)?,
        "providers_template" => json!(keys::TEMPLATE),
        "model_save" => {
            let mut m: Model = de(&a["model"])?;
            m.name = m.name.trim().into();
            let prices = [m.price_in, m.price_out, m.price_cache_read, m.price_cache_write];
            if m.name.is_empty() || m.max_output < 256 || prices.iter().any(|p| !p.is_finite() || *p < 0.0) {
                return err("Preencha o modelo, os preços (0 se for gratuito) e o máximo de saída.");
            }
            if m.id.is_empty() {
                m.id = new_id();
            }
            db.save_model(&m)?;
            json!(m)
        }
        "profile_save" => {
            json!(emma::save_skill(db, de(&a["profile"])?)?)
        }
        "emma_save" => {
            emma::save(db, s(a, "personality")?, s(a, "model_id")?, s(a, "effort")?)?;
            Value::Null
        }
        "emma_export" => json!(emma::export(e)?),
        "emma_import" => emma::import(e, s(a, "text")?)?,
        "settings_save" => {
            let limit = a["task_limit_usd"].as_f64().filter(|v| (0.01..=1000.0).contains(v));
            let idle = a["idle_secs"].as_u64().filter(|v| (10..=900).contains(v));
            let (Some(l), Some(i)) = (limit, idle) else {
                return err("Use um limite entre US$ 0,01 e 1000 e uma espera entre 10 e 900 segundos.");
            };
            db.set_setting("task_limit_usd", &l.to_string())?;
            db.set_setting("idle_secs", &i.to_string())?;
            Value::Null
        }
        _ => return err(format!("Comando desconhecido: {cmd}")),
    })
}
