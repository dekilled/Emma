//! Plug-ins do Lumna: manifesto + HTML único, guardados na pasta de dados do app.
//! A UI roda em iframe sandbox na tela; aqui ficam validação, storage, HTTP e o
//! dispatch das ferramentas declaradas — é este recibo que a Emma cita, nunca a palavra dela.

use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const PERMISSIONS: [&str; 5] = ["storage", "http", "notify", "voice", "emma"];
const MAX_HTML: usize = 512 * 1024;
const MAX_MANIFEST: usize = 64 * 1024;
const MAX_DATA: usize = 1024 * 1024;
const MAX_HTTP: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingField {
    pub key: String,
    pub label: String,
    #[serde(default = "text_kind")]
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub default: Value,
}
fn text_kind() -> String { "text".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginTool {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
    /// Ação declarativa: {kind: storage_get|storage_set|storage_append|storage_delete|http_get|notify, ...}
    pub action: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "puzzle")]
    pub icon: String,
    #[serde(default = "one")]
    pub version: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub settings: Vec<SettingField>,
    #[serde(default)]
    pub tools: Vec<PluginTool>,
}
fn puzzle() -> String { "🧩".into() }
fn one() -> String { "1.0.0".into() }

#[derive(Debug, Clone, Serialize)]
pub struct Plugin {
    pub manifest: Manifest,
    pub enabled: bool,
    pub settings: Value,
}

fn slug_ok(id: &str) -> bool {
    (2..=41).contains(&id.len())
        && id.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
fn tool_ok(name: &str) -> bool {
    (2..=41).contains(&name.len())
        && name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn action_permission(kind: &str) -> Option<&'static str> {
    match kind {
        "storage_get" | "storage_set" | "storage_append" | "storage_delete" => Some("storage"),
        "http_get" => Some("http"),
        "notify" => Some("notify"),
        _ => None,
    }
}

/// Limite dos provedores para nome de ferramenta.
pub const TOOL_NAME_MAX: usize = 64;

pub fn tool_id(plugin: &str, tool: &str) -> String {
    format!("plugin_{plugin}_{tool}")
}

/// As ferramentas dos plug-ins vão em todo pedido ao modelo: uma mal descrita derrubaria
/// a conversa inteira, então o formato é conferido antes. Nulo quer dizer "sem parâmetros".
pub fn schema_problem(schema: &Value) -> Option<String> {
    if schema.is_null() {
        return None;
    }
    if schema["type"] != "object" {
        return Some("o topo precisa ter \"type\": \"object\"".into());
    }
    if ["oneOf", "anyOf", "allOf"].iter().any(|k| schema.get(k).is_some()) {
        return Some("oneOf, anyOf e allOf não podem ficar no topo".into());
    }
    part_problem(schema, "input_schema")
}

fn part_problem(v: &Value, at: &str) -> Option<String> {
    const TYPES: [&str; 7] = ["string", "number", "integer", "boolean", "array", "object", "null"];
    if v.is_boolean() {
        return None;
    }
    let Some(o) = v.as_object() else { return Some(format!("{at} precisa ser um objeto")) };
    let known = |t: &Value| t.as_str().is_some_and(|t| TYPES.contains(&t));
    for (k, x) in o {
        let bad = match k.as_str() {
            "type" => !(known(x) || x.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(known))),
            "description" | "title" | "format" | "pattern" => !x.is_string(),
            "enum" => x.as_array().is_none_or(|a| a.is_empty()),
            "required" => x.as_array().is_none_or(|a| a.iter().any(|r| !r.is_string())),
            "minimum" | "maximum" | "minLength" | "maxLength" | "minItems" | "maxItems" => !x.is_number(),
            "properties" => match x.as_object() {
                None => true,
                Some(ps) => {
                    if let Some(name) = ps.keys().find(|n| n.is_empty() || n.len() > 64 || !n.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))) {
                        return Some(format!("o campo \"{name}\" só pode ter letras sem acento, números, ponto, hífen e underline"));
                    }
                    if let Some(p) = ps.iter().find_map(|(n, p)| part_problem(p, n)) {
                        return Some(p);
                    }
                    false
                }
            },
            "items" | "additionalProperties" => {
                if let Some(p) = part_problem(x, k) {
                    return Some(p);
                }
                false
            }
            "anyOf" | "oneOf" | "allOf" => match x.as_array() {
                None => true,
                Some(a) if a.is_empty() => true,
                Some(a) => {
                    if let Some(p) = a.iter().find_map(|p| part_problem(p, k)) {
                        return Some(p);
                    }
                    false
                }
            },
            _ => false,
        };
        if bad {
            return Some(format!("{k} está errado em {at}"));
        }
    }
    None
}

pub fn validate(m: &Manifest, html: &str) -> Result<()> {
    if !slug_ok(&m.id) {
        return err("O id do plug-in precisa ser um slug: letras minúsculas, números e hífen, de 2 a 41 caracteres.");
    }
    if m.name.trim().is_empty() || m.name.chars().count() > 60 {
        return err("O plug-in precisa de um nome de até 60 caracteres.");
    }
    if m.description.chars().count() > 300 || m.icon.chars().count() > 8 {
        return err("Descrição de até 300 caracteres e ícone curto (um emoji).");
    }
    if html.trim().is_empty() || html.len() > MAX_HTML {
        return err("A UI do plug-in é um HTML único, não vazio, de até 512 KB.");
    }
    if serde_json::to_string(m)?.len() > MAX_MANIFEST {
        return err("O manifesto passou de 64 KB.");
    }
    for p in &m.permissions {
        if !PERMISSIONS.contains(&p.as_str()) {
            return err(format!("Permissão desconhecida: {p}. As que existem: {}.", PERMISSIONS.join(", ")));
        }
    }
    let mut keys = vec![];
    for f in &m.settings {
        if !tool_ok(&f.key) || f.label.trim().is_empty() || !matches!(f.kind.as_str(), "text" | "number" | "boolean" | "select") {
            return err(format!("Configuração inválida: {} (key slug_com_underline, label e tipo text/number/boolean/select).", f.key));
        }
        if keys.contains(&f.key) {
            return err(format!("Configuração repetida: {}", f.key));
        }
        keys.push(f.key.clone());
    }
    let mut names = vec![];
    for t in &m.tools {
        if !tool_ok(&t.name) || t.description.trim().is_empty() {
            return err(format!("Ferramenta inválida: {} (nome slug_com_underline e descrição).", t.name));
        }
        if names.contains(&t.name) {
            return err(format!("Ferramenta repetida: {}", t.name));
        }
        names.push(t.name.clone());
        if tool_id(&m.id, &t.name).len() > TOOL_NAME_MAX {
            return err(format!("O nome da ferramenta {} ficou comprido demais junto com o id do plug-in. Encurte um dos dois.", t.name));
        }
        if let Some(why) = schema_problem(&t.input_schema) {
            return err(format!("O input_schema da ferramenta {} está inválido: {why}. O formato é {{\"type\":\"object\",\"properties\":{{\"campo\":{{\"type\":\"string\",\"description\":\"...\"}}}},\"required\":[\"campo\"]}}.", t.name));
        }
        let kind = t.action["kind"].as_str().unwrap_or("");
        let Some(perm) = action_permission(kind) else {
            return err(format!("Ação desconhecida na ferramenta {}: {kind}. Use storage_get, storage_set, storage_append, storage_delete, http_get ou notify.", t.name));
        };
        if !m.permissions.iter().any(|p| p == perm) {
            return err(format!("A ferramenta {} usa {kind}, mas o manifesto não declara a permissão {perm}.", t.name));
        }
        if kind.starts_with("storage_") && t.action["key"].as_str().is_none_or(|k| k.trim().is_empty()) {
            return err(format!("A ferramenta {} precisa de action.key.", t.name));
        }
        if kind == "http_get" && t.action["url"].as_str().is_none_or(|u| u.trim().is_empty()) {
            return err(format!("A ferramenta {} precisa de action.url.", t.name));
        }
    }
    Ok(())
}

fn dir_of(root: &Path, id: &str) -> Result<PathBuf> {
    if !slug_ok(id) {
        return err(format!("Id de plug-in inválido: {id}"));
    }
    Ok(root.join(id))
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    settings: Map<String, Value>,
}
fn yes() -> bool { true }

fn read_state(dir: &Path) -> State {
    std::fs::read_to_string(dir.join("state.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}
fn write_state(dir: &Path, s: &State) -> Result<()> {
    std::fs::write(dir.join("state.json"), serde_json::to_string_pretty(s)?)?;
    Ok(())
}

fn merged_settings(m: &Manifest, s: &State) -> Value {
    let mut out = Map::new();
    for f in &m.settings {
        out.insert(f.key.clone(), s.settings.get(&f.key).cloned().unwrap_or_else(|| f.default.clone()));
    }
    Value::Object(out)
}

pub fn list(root: &Path) -> Result<Vec<Plugin>> {
    ensure_seeded(root)?;
    let mut out = vec![];
    let Ok(entries) = std::fs::read_dir(root) else { return Ok(out) };
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(dir.join("manifest.json")) else { continue };
        let Ok(manifest) = serde_json::from_str::<Manifest>(&text) else { continue };
        let state = read_state(&dir);
        out.push(Plugin { settings: merged_settings(&manifest, &state), enabled: state.enabled, manifest });
    }
    out.sort_by(|a, b| a.manifest.name.to_lowercase().cmp(&b.manifest.name.to_lowercase()));
    Ok(out)
}

pub fn get(root: &Path, id: &str) -> Result<Plugin> {
    list(root)?.into_iter().find(|p| p.manifest.id == id).ok_or_else(|| crate::Error(format!("Não existe plug-in com id \"{id}\".")))
}

pub fn html(root: &Path, id: &str) -> Result<String> {
    let p = get(root, id)?;
    if !p.enabled {
        return err(format!("O plug-in \"{}\" está desativado.", p.manifest.name));
    }
    Ok(std::fs::read_to_string(dir_of(root, id)?.join("index.html"))?)
}

/// A tela pronta para a moldura: política de segurança, tema e ponte vêm antes do código dele.
/// Ela tem endereço próprio porque uma moldura com `srcDoc` herda a política do app,
/// que barra todo script embutido.
pub fn page(root: &Path, id: &str) -> Result<String> {
    let body = html(root, id)?;
    let p = get(root, id)?;
    // Imagem de fora também é internet: sem a permissão, seria um jeito de vazar dados.
    let img = if p.manifest.permissions.iter().any(|x| x == "http") { " https:" } else { "" };
    let perms = serde_json::to_string(&p.manifest.permissions)?.replace('<', "\\u003c");
    let head = format!(
        "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
         img-src data: blob:{img}; media-src data: blob:; font-src data:; form-action 'none'; base-uri 'none'\">\
         <style>{}</style><script>{}</script>",
        include_str!("plugin.css"),
        include_str!("plugin.js").replace("__PERMISSOES__", &perms),
    );
    // O erro sai com a linha do HTML dela, não com a da página montada.
    Ok(head.replace("__LINHAS__", &head.matches('\n').count().to_string()) + &body)
}

/// O que o app viu ao abrir a tela e tocar nos botões. Some quando a tela muda.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Check {
    #[serde(default)]
    pub problems: Vec<String>,
    /// Botões que não fizeram nada quando tocados.
    #[serde(default)]
    pub dead: Vec<String>,
    #[serde(default)]
    pub buttons: usize,
}

pub fn save_check(root: &Path, id: &str, c: &Check) -> Result<()> {
    std::fs::write(dir_of(root, id)?.join("check.json"), serde_json::to_string(c)?)?;
    Ok(())
}

pub fn last_check(root: &Path, id: &str) -> Option<Check> {
    let dir = dir_of(root, id).ok()?;
    serde_json::from_str(&std::fs::read_to_string(dir.join("check.json")).ok()?).ok()
}

/// Recibo conferido no disco: manifesto presente, íntegro e com o id certo,
/// tela presente e não vazia. É isto que o ledger aceita como gravação de plug-in —
/// plug-in mora na pasta de dados do app, não na pasta do projeto.
pub fn verify_on_disk(root: &Path, id: &str) -> Result<Plugin> {
    let dir = dir_of(root, id)?;
    let text = std::fs::read_to_string(dir.join("manifest.json"))
        .map_err(|_| crate::Error(format!("O manifesto do plug-in \"{id}\" não está no disco.")))?;
    if text.trim().is_empty() {
        return err(format!("O manifesto do plug-in \"{id}\" está vazio no disco."));
    }
    let manifest: Manifest = serde_json::from_str(&text)
        .map_err(|e| crate::Error(format!("O manifesto do plug-in \"{id}\" está ilegível no disco: {e}")))?;
    if manifest.id != id {
        return err(format!("O manifesto no disco é do plug-in \"{}\", não de \"{id}\".", manifest.id));
    }
    let html = std::fs::read_to_string(dir.join("index.html"))
        .map_err(|_| crate::Error(format!("A tela do plug-in \"{id}\" não está no disco.")))?;
    if html.trim().is_empty() {
        return err(format!("A tela do plug-in \"{id}\" está vazia no disco."));
    }
    get(root, id)
}

/// Apontamentos leves de qualidade da tela, para a Emma corrigir antes de entregar.
/// Não barram a criação: são o critério de revisão, não uma parede.
pub fn quality_notes(html: &str) -> Vec<String> {
    let low = html.to_lowercase();
    let has_class = |name: &str| {
        low.contains(&format!("class=\"{name}"))
            || low.contains(&format!("class='{name}"))
            || low.contains(&format!(" {name}\""))
            || low.contains(&format!(" {name}'"))
            || low.contains(&format!(" {name} "))
    };
    let mut notes = vec![];
    // Dentro da moldura isolada o navegador nega estes; o caminho é a ponte.
    if ["speechrecognition", "getusermedia", "mediarecorder", "speechsynthesis"].iter().any(|x| low.contains(x)) {
        notes.push("a tela tenta usar o microfone ou a voz do navegador, que não funcionam aqui: use Lumna.voice.listen e Lumna.voice.say, com a permissão voice".into());
    }
    if ["localstorage", "sessionstorage", "indexeddb"].iter().any(|x| low.contains(x)) {
        notes.push("localStorage, sessionStorage e IndexedDB não existem na tela: guarde com Lumna.storage, com a permissão storage".into());
    }
    if !has_class("screen") {
        notes.push("a tela não usa a estrutura de tela cheia do tema (.screen); sem ela o plug-in vira um retângulo solto".into());
    }
    if !has_class("hero") {
        notes.push("falta o cabeçalho com ícone, título e resumo (.hero), para ele saber onde está".into());
    }
    if !["panel", "rows", "row", "chips"].iter().any(|c| has_class(c)) {
        notes.push("o conteúdo não usa painéis nem listas do tema (.panel, .rows, .chips); texto solto parece inacabado".into());
    }
    if (low.contains("<ul") || low.contains("http(")) && !has_class("empty") {
        notes.push("falta o estado vazio (.empty): quando não houver nada para mostrar, a tela precisa dizer isso com carinho, não ficar em branco".into());
    }
    if low.contains("background:#fff") || low.contains("background: #fff") || low.contains("background:white") || low.contains("background: white") {
        notes.push("há fundo branco fixo no código; use as cores do tema (var(--bg), var(--card), var(--text)) para combinar com o app".into());
    }
    if low.contains("<button") && !low.contains("primary") {
        notes.push("nenhum botão principal destacado (.primary); a ação mais importante precisa saltar aos olhos".into());
    }
    notes
}

pub fn create(root: &Path, manifest: &Manifest, html: &str) -> Result<Plugin> {
    validate(manifest, html)?;
    let dir = dir_of(root, &manifest.id)?;
    if dir.join("manifest.json").exists() {
        return err(format!("Já existe um plug-in com id \"{}\". Para mudar ele, atualize o existente; para um plug-in novo de verdade, escolha outro id. Nada foi criado agora.", manifest.id));
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("manifest.json"), serde_json::to_string_pretty(manifest)?)?;
    std::fs::write(dir.join("index.html"), html)?;
    write_state(&dir, &State { enabled: true, settings: Map::new() })?;
    // Recibo: relê do disco antes de dizer que existe.
    verify_on_disk(root, &manifest.id)
}

pub fn update(root: &Path, id: &str, manifest: Option<&Manifest>, html: Option<&str>) -> Result<Plugin> {
    let current = get(root, id)?;
    let dir = dir_of(root, id)?;
    let new_manifest = manifest.cloned().unwrap_or_else(|| current.manifest.clone());
    if new_manifest.id != id {
        return err("O id do plug-in não muda numa atualização.");
    }
    let new_html = match html {
        Some(h) => h.to_string(),
        None => std::fs::read_to_string(dir.join("index.html"))?,
    };
    validate(&new_manifest, &new_html)?;
    std::fs::write(dir.join("manifest.json"), serde_json::to_string_pretty(&new_manifest)?)?;
    std::fs::write(dir.join("index.html"), &new_html)?;
    let _ = std::fs::remove_file(dir.join("check.json"));
    verify_on_disk(root, id)
}

pub fn delete(root: &Path, id: &str) -> Result<String> {
    let p = get(root, id)?;
    let dir = dir_of(root, id)?;
    std::fs::remove_dir_all(&dir)?;
    if dir.exists() {
        return err(format!("O plug-in \"{}\" continua no disco depois de apagar.", p.manifest.name));
    }
    Ok(p.manifest.name)
}

pub fn set_enabled(root: &Path, id: &str, enabled: bool) -> Result<Plugin> {
    get(root, id)?;
    let dir = dir_of(root, id)?;
    let mut s = read_state(&dir);
    s.enabled = enabled;
    write_state(&dir, &s)?;
    let p = verify_on_disk(root, id)?;
    if p.enabled != enabled {
        return err("O liga/desliga não ficou gravado no disco.");
    }
    Ok(p)
}

pub fn set_settings(root: &Path, id: &str, values: &Value) -> Result<Plugin> {
    let p = get(root, id)?;
    let dir = dir_of(root, id)?;
    let mut s = read_state(&dir);
    let Some(obj) = values.as_object() else { return err("Configurações precisam vir como objeto.") };
    for f in &p.manifest.settings {
        if let Some(v) = obj.get(&f.key) {
            s.settings.insert(f.key.clone(), v.clone());
        }
    }
    write_state(&dir, &s)?;
    get(root, id)
}

// ---- Storage próprio do plug-in (data.json) ----

fn read_data(dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(dir.join("data.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}
fn write_data(dir: &Path, data: &Map<String, Value>) -> Result<()> {
    let text = serde_json::to_string(data)?;
    if text.len() > MAX_DATA {
        return err("Os dados deste plug-in passaram de 1 MB. Nada foi gravado.");
    }
    std::fs::write(dir.join("data.json"), text)?;
    Ok(())
}

fn need(p: &Plugin, perm: &str) -> Result<()> {
    if p.manifest.permissions.iter().any(|x| x == perm) {
        Ok(())
    } else {
        err(format!("O plug-in \"{}\" não tem a permissão {perm}. Ela é declarada no manifesto.", p.manifest.name))
    }
}

/// O plug-in está aceso e declarou a permissão.
pub fn allowed(root: &Path, id: &str, perm: &str) -> Result<Plugin> {
    let p = get(root, id)?;
    if !p.enabled {
        return err(format!("O plug-in \"{}\" está desativado.", p.manifest.name));
    }
    need(&p, perm)?;
    Ok(p)
}

pub fn storage(root: &Path, id: &str, op: &str, key: &str, value: Option<Value>) -> Result<Value> {
    let p = get(root, id)?;
    if !p.enabled {
        return err(format!("O plug-in \"{}\" está desativado.", p.manifest.name));
    }
    need(&p, "storage")?;
    if key.trim().is_empty() || key.len() > 120 {
        return err("Chave de storage vazia ou longa demais.");
    }
    let dir = dir_of(root, id)?;
    let mut data = read_data(&dir);
    match op {
        "get" => Ok(data.get(key).cloned().unwrap_or(Value::Null)),
        "list" => Ok(json!(data.keys().collect::<Vec<_>>())),
        "set" => {
            data.insert(key.into(), value.unwrap_or(Value::Null));
            write_data(&dir, &data)?;
            Ok(json!({"ok": true, "key": key}))
        }
        "append" => {
            let entry = data.entry(key.to_string()).or_insert_with(|| json!([]));
            let Some(list) = entry.as_array_mut() else { return err(format!("\"{key}\" não é uma lista.")) };
            list.push(value.unwrap_or(Value::Null));
            let n = list.len();
            write_data(&dir, &data)?;
            Ok(json!({"ok": true, "key": key, "items": n}))
        }
        "delete" => {
            let existed = data.remove(key).is_some();
            write_data(&dir, &data)?;
            Ok(json!({"ok": true, "key": key, "existed": existed}))
        }
        _ => err(format!("Operação de storage desconhecida: {op}")),
    }
}

// ---- HTTP pelo lado nativo ----

/// Só endereço público da internet.
fn public(url: &reqwest::Url) -> Result<()> {
    if !matches!(url.scheme(), "http" | "https") {
        return err("Só http e https.");
    }
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']).to_string();
    let private = host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| match ip {
            std::net::IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified(),
            std::net::IpAddr::V6(v) => v.is_loopback() || v.is_unspecified(),
        });
    if private { err("Plug-in não acessa endereços da rede local.") } else { Ok(()) }
}

pub fn http_get(url: &str) -> Result<Value> {
    let parsed = reqwest::Url::parse(url).map_err(|_| crate::Error(format!("URL inválida: {url}")))?;
    public(&parsed)?;
    // O cliente bloqueante derruba a tarefa se rodar numa thread do motor assíncrono; por isso a própria.
    let run = move || std::thread::spawn(move || fetch(parsed)).join().unwrap_or_else(|_| err("A busca parou no meio."));
    match tokio::runtime::Handle::try_current() {
        Ok(h) if h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => tokio::task::block_in_place(run),
        _ => run(),
    }
}

fn fetch(url: reqwest::Url) -> Result<Value> {
    use std::io::Read;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() > 5 || public(a.url()).is_err() { a.stop() } else { a.follow() }
        }))
        .user_agent("Lumna (plug-in)")
        .build()
        .map_err(|e| crate::Error(format!("HTTP: {e}")))?;
    let resp = client.get(url.clone()).send().map_err(|e| crate::Error(format!("Não consegui buscar {url}: {e}")))?;
    let status = resp.status().as_u16();
    let mut bytes = vec![];
    resp.take(MAX_HTTP as u64 + 1).read_to_end(&mut bytes).map_err(|e| crate::Error(format!("HTTP: {e}")))?;
    if bytes.len() > MAX_HTTP {
        return err("A resposta passou de 2 MB.");
    }
    Ok(json!({"status": status, "body": String::from_utf8_lossy(&bytes)}))
}

// ---- Chamada de ferramenta declarada ----

fn fill(template: &str, input: &Value, settings: &Value) -> String {
    let mut out = template.to_string();
    for (prefix, src) in [("input", input), ("settings", settings)] {
        if let Some(obj) = src.as_object() {
            for (k, v) in obj {
                let text = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                out = out.replace(&format!("{{{{{prefix}.{k}}}}}"), &text);
            }
        }
    }
    out
}

pub fn call_tool(root: &Path, id: &str, tool: &str, input: &Value) -> Result<Value> {
    let p = get(root, id)?;
    if !p.enabled {
        return err(format!("O plug-in \"{}\" está desativado, então a ferramenta {tool} não roda.", p.manifest.name));
    }
    let Some(t) = p.manifest.tools.iter().find(|t| t.name == tool) else {
        return err(format!("O plug-in \"{}\" não declara a ferramenta {tool}. As dele: {}.", p.manifest.name,
            p.manifest.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")));
    };
    let kind = t.action["kind"].as_str().unwrap_or("");
    let key = t.action["key"].as_str().unwrap_or("");
    match kind {
        "storage_get" => storage(root, id, "get", key, None),
        "storage_list" => storage(root, id, "list", key, None),
        "storage_set" => storage(root, id, "set", key, Some(input.clone())),
        "storage_append" => storage(root, id, "append", key, Some(input.clone())),
        "storage_delete" => storage(root, id, "delete", key, None),
        "http_get" => {
            need(&p, "http")?;
            http_get(&fill(t.action["url"].as_str().unwrap_or(""), input, &p.settings))
        }
        "notify" => {
            need(&p, "notify")?;
            Ok(json!({"notify": {
                "title": fill(t.action["title"].as_str().unwrap_or(&p.manifest.name), input, &p.settings),
                "body": fill(t.action["body"].as_str().unwrap_or(""), input, &p.settings),
            }}))
        }
        _ => err(format!("Ação desconhecida: {kind}")),
    }
}

/// Ponte da UI do plug-in (iframe sandbox -> tela -> aqui). Permissão é conferida aqui,
/// nunca confiando no que o HTML diz de si mesmo.
pub fn bridge(root: &Path, id: &str, method: &str, params: &Value) -> Result<Value> {
    let p = get(root, id)?;
    if !p.enabled {
        return err(format!("O plug-in \"{}\" está desativado.", p.manifest.name));
    }
    match method {
        "settings.get" => Ok(p.settings.clone()),
        "storage.get" => storage(root, id, "get", params["key"].as_str().unwrap_or(""), None),
        "storage.set" => storage(root, id, "set", params["key"].as_str().unwrap_or(""), Some(params["value"].clone())),
        "storage.list" => storage(root, id, "list", "x", None),
        "storage.delete" => storage(root, id, "delete", params["key"].as_str().unwrap_or(""), None),
        "http.get" => {
            need(&p, "http")?;
            http_get(params["url"].as_str().unwrap_or(""))
        }
        "notify" => {
            need(&p, "notify")?;
            Ok(json!({"notify": {"title": params["title"].as_str().unwrap_or(&p.manifest.name), "body": params["body"].as_str().unwrap_or("")}}))
        }
        _ => err(format!("Método desconhecido da ponte: {method}")),
    }
}

// ---- Exemplos semeados na primeira execução ----

/// Versão dos exemplos de fábrica. Subir aqui atualiza manifesto e HTML dos seeds
/// já instalados, sem tocar em dados, configurações nem no liga/desliga da pessoa.
const SEED_VERSION: &str = "2";

pub fn ensure_seeded(root: &Path) -> Result<()> {
    std::fs::create_dir_all(root)?;
    let marker = root.join(".seeded");
    let installed = std::fs::read_to_string(&marker).unwrap_or_default();
    if installed.trim() == SEED_VERSION {
        return Ok(());
    }
    for (manifest, html) in seeds() {
        let dir = dir_of(root, &manifest.id)?;
        if dir.join("manifest.json").exists() {
            // Migração: só a cara muda; data.json e state.json ficam como estão.
            std::fs::write(dir.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
            std::fs::write(dir.join("index.html"), html)?;
        } else if installed.is_empty() {
            // Primeira execução semeia; depois, seed apagado não ressuscita.
            create(root, &manifest, html)?;
        }
    }
    std::fs::write(marker, SEED_VERSION)?;
    Ok(())
}

/// Pacote de um plug-in para exportar/importar: um JSON único, fácil de mandar e guardar.
pub fn package(root: &Path, id: &str) -> Result<Value> {
    let p = get(root, id)?;
    let html = std::fs::read_to_string(dir_of(root, id)?.join("index.html"))?;
    Ok(json!({"format": "lumna-plugin", "version": 1, "manifest": p.manifest, "html": html}))
}

pub fn import_package(root: &Path, package: &Value) -> Result<Plugin> {
    if package["format"].as_str() != Some("lumna-plugin") {
        return err("Este arquivo não é um pacote de plug-in do Lumna (falta \"format\": \"lumna-plugin\").");
    }
    let manifest: Manifest = serde_json::from_value(package["manifest"].clone())
        .map_err(|e| crate::Error(format!("Manifesto do pacote inválido: {e}")))?;
    let html = package["html"].as_str().unwrap_or("");
    create(root, &manifest, html)
}

fn seeds() -> Vec<(Manifest, &'static str)> {
    vec![
        (
            serde_json::from_value(json!({
                "id": "lembretes", "name": "Lembretes", "icon": "⏰", "version": "2.0.0",
                "description": "Lista de lembretes com horário. A Emma também pode adicionar e ler.",
                "permissions": ["storage", "notify"],
                "settings": [],
                "tools": [
                    {"name": "add_reminder", "description": "Adiciona um lembrete com texto e horário (ISO 8601 local, ex. 2026-12-31T18:00).",
                     "input_schema": {"type": "object", "properties": {"text": {"type": "string"}, "at": {"type": "string"}}, "required": ["text", "at"]},
                     "action": {"kind": "storage_append", "key": "reminders"}},
                    {"name": "list_reminders", "description": "Lista os lembretes guardados.",
                     "input_schema": {"type": "object", "properties": {}},
                     "action": {"kind": "storage_get", "key": "reminders"}}
                ]
            })).unwrap(),
            include_str!("plugins_seed/lembretes.html"),
        ),
        (
            serde_json::from_value(json!({
                "id": "noticias", "name": "Notícias", "icon": "📰", "version": "2.0.0",
                "description": "Feed RSS configurável. A Emma pode buscar as manchetes.",
                "permissions": ["http", "storage"],
                "settings": [{"key": "feed_url", "label": "URL do feed RSS", "kind": "text", "default": "https://g1.globo.com/rss/g1/"}],
                "tools": [
                    {"name": "latest_news", "description": "Busca o feed RSS configurado e devolve o XML com as manchetes.",
                     "input_schema": {"type": "object", "properties": {}},
                     "action": {"kind": "http_get", "url": "{{settings.feed_url}}"}}
                ]
            })).unwrap(),
            include_str!("plugins_seed/noticias.html"),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lista que a Emma lê acompanha o app: seção nova, permissão nova ou função nova da ponte
    /// sem explicação para ela para aqui.
    #[test]
    fn a_emma_conhece_o_app() {
        let app = crate::context::APP;
        let screens = include_str!("../../../src/Settings.tsx");
        let names: Vec<_> = screens.lines().filter(|l| l.contains("{ key: \"") && l.contains("hint:")).map(|l| l.split("name: \"").nth(1).unwrap().split('"').next().unwrap()).collect();
        assert!(names.len() >= 7, "{names:?}");
        for n in names {
            assert!(app.contains(n), "app.md não fala da seção {n}");
        }
        let defs = crate::tools::defs(true, "chat", false, &[], &[]);
        let create = defs.iter().find(|t| t.name == "plugin_create").unwrap();
        let text = format!("{} {}", create.description, create.schema);
        for p in PERMISSIONS {
            assert!(text.contains(p), "falta a permissão {p}");
        }
        for m in include_str!("plugin.js").split("call(\"").skip(1).map(|x| x.split('"').next().unwrap()).filter(|m| m.contains('.') && *m != "settings.get" && *m != "http.get") {
            assert!(text.contains(m), "falta {m} na explicação da ponte");
        }
    }

    fn manifest() -> Manifest {
        serde_json::from_value(json!({
            "id": "teste", "name": "Teste", "permissions": ["storage"],
            "tools": [{"name": "guardar", "description": "Guarda", "action": {"kind": "storage_append", "key": "itens"}},
                      {"name": "ler", "description": "Lê", "action": {"kind": "storage_get", "key": "itens"}}]
        })).unwrap()
    }

    #[test]
    fn valida_manifesto_e_permissoes() {
        assert!(validate(&manifest(), "<p>oi</p>").is_ok());
        let mut bad = manifest();
        bad.id = "../fora".into();
        assert!(validate(&bad, "<p>oi</p>").is_err());
        let mut sem_perm = manifest();
        sem_perm.permissions.clear();
        assert!(validate(&sem_perm, "<p>oi</p>").is_err());
        let mut http = manifest();
        http.tools[0].action = json!({"kind": "http_get", "url": "https://exemplo.com"});
        assert!(validate(&http, "<p>oi</p>").is_err());
    }

    #[test]
    fn cria_chama_e_apaga_com_recibo() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let p = create(root, &manifest(), "<p>oi</p>").unwrap();
        assert!(p.enabled);
        assert!(create(root, &manifest(), "<p>oi</p>").is_err());
        call_tool(root, "teste", "guardar", &json!({"text": "a"})).unwrap();
        let got = call_tool(root, "teste", "ler", &json!({})).unwrap();
        assert_eq!(got, json!([{"text": "a"}]));
        set_enabled(root, "teste", false).unwrap();
        assert!(call_tool(root, "teste", "ler", &json!({})).is_err());
        assert!(html(root, "teste").is_err());
        delete(root, "teste").unwrap();
        assert!(get(root, "teste").is_err());
    }

    #[test]
    fn sementes_nascem_uma_vez() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let all = list(root).unwrap();
        assert_eq!(all.len(), 2);
        delete(root, "lembretes").unwrap();
        assert_eq!(list(root).unwrap().len(), 1);
    }

    #[test]
    fn migracao_dos_seeds_preserva_dados_e_estado() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        list(root).unwrap();
        call_tool(root, "lembretes", "add_reminder", &json!({"text": "x", "at": "2027-01-01T10:00"})).unwrap();
        set_enabled(root, "lembretes", false).unwrap();
        delete(root, "noticias").unwrap();
        // Simula a v0.4.0: marcador antigo e HTML velho, com dado e estado da pessoa.
        std::fs::write(root.join(".seeded"), "1").unwrap();
        std::fs::write(root.join("lembretes/index.html"), "<p>velho</p>").unwrap();
        let all = list(root).unwrap();
        assert_eq!(all.len(), 1, "seed apagado não ressuscita na migração");
        let l = &all[0];
        assert_eq!(l.manifest.version, "2.0.0");
        assert!(!l.enabled, "liga/desliga preservado");
        assert!(std::fs::read_to_string(root.join("lembretes/index.html")).unwrap().contains("hero"));
        set_enabled(root, "lembretes", true).unwrap();
        assert_eq!(call_tool(root, "lembretes", "list_reminders", &json!({})).unwrap(),
                   json!([{"text": "x", "at": "2027-01-01T10:00"}]), "dados preservados");
    }

    #[test]
    fn exporta_e_importa_pacote() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        create(root, &manifest(), "<p>oi</p>").unwrap();
        let pkg = package(root, "teste").unwrap();
        assert_eq!(pkg["format"], "lumna-plugin");
        assert!(import_package(root, &pkg).is_err(), "id repetido não importa por cima");
        delete(root, "teste").unwrap();
        let back = import_package(root, &pkg).unwrap();
        assert_eq!(back.manifest.id, "teste");
        assert!(import_package(root, &json!({"format": "outra"})).is_err());
    }

    #[test]
    fn recibo_conferido_no_disco_e_qualidade_da_tela() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let boa = "<main class=\"screen\"><header class=\"hero\"><h1>Teste</h1></header>\
                   <div class=\"panel\"><button class=\"primary big\">Guardar</button></div>\
                   <ul class=\"rows\"></ul><div class=\"empty\">Nada ainda.</div></main>";
        create(root, &manifest(), boa).unwrap();
        assert!(verify_on_disk(root, "teste").is_ok());
        assert!(quality_notes(boa).is_empty(), "{:?}", quality_notes(boa));
        let furrequinha = "<p>oi</p><button>ok</button>";
        let notes = quality_notes(furrequinha);
        assert!(notes.iter().any(|n| n.contains(".screen")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains(".hero")), "{notes:?}");
        // Tela apagada do disco não sustenta recibo.
        std::fs::remove_file(root.join("teste/index.html")).unwrap();
        assert!(verify_on_disk(root, "teste").is_err());
    }

    #[test]
    fn ferramenta_mal_descrita_nao_entra() {
        let ok = |v: Value| schema_problem(&v).is_none();
        assert!(ok(Value::Null));
        assert!(ok(json!({"type": "object", "properties": {"a": {"type": ["string", "null"]}, "l": {"type": "array", "items": {"type": "number"}}}, "required": ["a"]})));
        for ruim in [json!({"type": "string"}), json!({"a": "texto"}), json!({"type": "object", "properties": {"a": "texto"}}),
            json!({"type": "object", "properties": {"a": {"type": "texto"}}}), json!({"type": "object", "properties": {"data início": {"type": "string"}}}),
            json!({"type": "object", "properties": {}, "required": "a"}), json!([])] {
            assert!(!ok(ruim.clone()), "{ruim}");
        }
        let mut m = manifest();
        m.tools[0].input_schema = json!({"type": "string"});
        assert!(validate(&m, "<p>oi</p>").is_err());
        let mut m = manifest();
        m.id = "a".repeat(41);
        m.tools[0].name = "b".repeat(30);
        assert!(validate(&m, "<p>oi</p>").is_err());
    }

    #[test]
    fn tela_sai_com_ponte_e_politica_propria() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        create(root, &manifest(), "<p>oi</p>").unwrap();
        let p = page(root, "teste").unwrap();
        assert!(p.contains("window.Lumna") && p.contains(r#"const can = ["storage"]"#) && p.ends_with("<p>oi</p>"));
        assert!(p.contains("img-src data: blob:;"), "sem internet, imagem de fora não entra");
        assert!(page(root, "noticias").unwrap().contains("img-src data: blob: https:;"));
        save_check(root, "teste", &Check { problems: vec!["x".into()], ..Default::default() }).unwrap();
        assert!(last_check(root, "teste").is_some());
        update(root, "teste", None, Some("<p>novo</p>")).unwrap();
        assert!(last_check(root, "teste").is_none(), "tela nova, conferência nova");
    }

    #[test]
    fn http_recusa_rede_local() {
        assert!(http_get("http://[::1]/x").is_err());
        assert!(http_get("http://127.0.0.1:8080/x").is_err());
        assert!(http_get("file:///etc/passwd").is_err());
    }
}
