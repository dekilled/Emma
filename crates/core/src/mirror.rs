//! Espelho do projeto na própria pasta: memória e fichas viram arquivos comuns, que dá para abrir
//! e editar em qualquer explorador, e um retrato interno permite reabrir o projeto depois de
//! reinstalar o app ou em outro aparelho.
//!
//! O que mudou fora do app desde a última sincronização entra no banco; o resto sai do banco.

use crate::db::{new_id, Db};
use crate::model::*;
use crate::{err, files, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub const MEMORY_FILE: &str = "Memória do projeto.md";
pub const CODE_FILE: &str = "Memória do Code.md";
pub const RECORDS_DIR: &str = "Fichas";
const STATE: &str = "projeto.json";

#[derive(Serialize, Deserialize, Clone)]
struct Written {
    id: String,
    hash: String,
}

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    version: u32,
    pub project: Project,
    memory: Memory,
    items: Vec<MemoryItem>,
    #[serde(default)]
    code_memory: Memory,
    #[serde(default)]
    code_items: Vec<MemoryItem>,
    records: Vec<Record>,
    base_files: Vec<String>,
    conversations: Vec<(Conversation, Vec<Message>)>,
    /// Arquivos que o app escreveu, para reconhecer o que foi mudado fora dele.
    written: BTreeMap<String, Written>,
}

/// Caminhos que o app mantém sozinho. A IA muda o banco, nunca estes arquivos.
pub fn is_mirror(path: &str) -> bool {
    let p = path.trim().replace('\\', "/").to_lowercase();
    let p = p.trim_start_matches("./");
    p == MEMORY_FILE.to_lowercase() || p == CODE_FILE.to_lowercase() || p.starts_with(&format!("{}/", RECORDS_DIR.to_lowercase()))
}

fn hash(s: &str) -> String {
    let h = s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

/// Nome aceito no Windows e no armazenamento do Android.
pub fn safe_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '-' } else { c }).take(80).collect();
    match s.trim().trim_end_matches('.').trim_start_matches('.').trim() {
        "" => "sem nome".into(),
        s => s.into(),
    }
}

pub fn read_snapshot(root: &Path) -> Result<Option<Snapshot>> {
    let p = root.join(files::INTERNAL).join(STATE);
    if !p.is_file() {
        return Ok(None);
    }
    let s: Snapshot = serde_json::from_slice(&std::fs::read(p)?)?;
    if s.version > 1 {
        return err("Este projeto foi gravado por uma versão mais nova do Lumna. Atualize o app.");
    }
    Ok(Some(s))
}

const SECTIONS: [&str; 5] = ["Onde paramos", "Status", "Pendente", "Feito", "Instruções de trabalho"];

fn memory_text(m: &Memory, items: &[MemoryItem]) -> Option<String> {
    let empty = [&m.where_stopped, &m.status, &m.work_instructions].iter().all(|s| s.trim().is_empty());
    if empty && items.is_empty() {
        return None;
    }
    let list = |done: bool| {
        items
            .iter()
            .filter(|i| i.done == done)
            .map(|i| format!("- [{}] {}", if done { "x" } else { " " }, i.text.replace('\n', " ")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let bodies = [m.where_stopped.trim().to_string(), m.status.trim().to_string(), list(false), list(true), m.work_instructions.trim().to_string()];
    Some(SECTIONS.iter().zip(bodies).map(|(t, b)| format!("## {t}\n\n{b}\n")).collect::<Vec<_>>().join("\n"))
}

/// Devolve as seções encontradas. Vazio quando o arquivo não tem o formato do app.
fn parse_memory(text: &str) -> HashMap<&'static str, String> {
    let mut out: HashMap<&'static str, String> = HashMap::new();
    let mut now = None;
    for line in text.lines() {
        let title = line.strip_prefix("## ").and_then(|t| SECTIONS.iter().find(|s| s.eq_ignore_ascii_case(t.trim())));
        if let Some(t) = title {
            now = Some(*t);
            out.entry(t).or_default();
        } else if let Some(t) = now {
            let b = out.entry(t).or_default();
            b.push_str(line);
            b.push('\n');
        }
    }
    out.values_mut().for_each(|v| *v = v.trim().to_string());
    out
}

fn record_paths(records: &[Record]) -> Vec<(String, &Record)> {
    let mut used = HashSet::new();
    let mut out = vec![];
    for r in records {
        let dir = if r.story.trim().is_empty() { RECORDS_DIR.into() } else { format!("{RECORDS_DIR}/{}", safe_name(&r.story)) };
        let stem = format!("{} - {}", safe_name(&r.kind), safe_name(&r.name));
        let mut p = format!("{dir}/{stem}.md");
        let mut n = 2;
        while !used.insert(p.to_lowercase()) {
            p = format!("{dir}/{stem} {n}.md");
            n += 1;
        }
        out.push((p, r));
    }
    out
}

fn record_text(r: &Record) -> String {
    format!("{}\n", r.content.trim())
}

/// Excluir uma ficha pelo explorador também a tira do banco.
pub fn forget(db: &Db, project_id: &str, path: &str) -> Result<()> {
    if path.eq_ignore_ascii_case(MEMORY_FILE) || path.eq_ignore_ascii_case(CODE_FILE) {
        return err("Este arquivo é a memória do projeto. Apague os itens pela aba Memória ou editando o texto dele.");
    }
    let (path, inside) = (path.to_lowercase(), format!("{}/", path.to_lowercase()));
    for (p, r) in record_paths(&db.records(project_id)?) {
        let p = p.to_lowercase();
        if p == path || p.starts_with(&inside) {
            db.soft_delete("records", &r.id)?;
        }
    }
    Ok(())
}

/// (história, tipo, nome) a partir de "Fichas/História/tipo - nome.md".
fn from_path(path: &str) -> Option<(String, String, String)> {
    let parts: Vec<_> = path.split('/').collect();
    let (story, file) = match parts[..] {
        [_, f] => ("", f),
        [_, s, f] => (s, f),
        _ => return None,
    };
    let stem = file.strip_suffix(".md").or_else(|| file.strip_suffix(".txt"))?;
    let (kind, name) = stem.split_once(" - ").unwrap_or(("ficha", stem));
    Some((story.into(), kind.trim().into(), name.trim().into()))
}

pub fn sync(db: &Db, project_id: &str, root: &Path) -> Result<()> {
    let old = read_snapshot(root)?;
    let code = crate::memory::key(project_id, "code");
    let memories = [(MEMORY_FILE, project_id), (CODE_FILE, code.as_str())];
    let mut foreign = vec![];

    // De fora para o banco.
    for (file, id) in memories {
        let Ok(text) = files::read_text(root, file) else { continue };
        let known = old.as_ref().and_then(|o| o.written.get(file));
        if known.is_none_or(|w| w.hash != hash(&text)) {
            let s = parse_memory(&text);
            if s.is_empty() {
                foreign.push(file);
            }
            let was = old.as_ref().map(|o| if file == CODE_FILE { (&o.code_memory, o.code_items.as_slice()) } else { (&o.memory, o.items.as_slice()) });
            pull_memory(db, id, &s, was)?;
        }
    }
    pull_records(db, project_id, root, old.as_ref())?;

    // Do banco para a pasta.
    let records = db.records(project_id)?;
    let mut want: BTreeMap<String, (String, String)> =
        record_paths(&records).into_iter().map(|(p, r)| (p, (r.id.clone(), record_text(r)))).collect();
    for (file, id) in memories.into_iter().filter(|(f, _)| !foreign.contains(f)) {
        if let Some(t) = memory_text(&db.memory(id)?, &db.memory_items(id)?) {
            want.insert(file.into(), (String::new(), t));
        }
    }
    let mut written = BTreeMap::new();
    for (path, (id, text)) in want {
        if files::read_text(root, &path).ok().as_deref() != Some(&text) {
            files::replace(root, &path, text.as_bytes())?;
        }
        written.insert(path, Written { id, hash: hash(&text) });
    }
    if let Some(o) = &old {
        for (path, w) in o.written.iter().filter(|(p, _)| !written.keys().any(|k| k.to_lowercase() == p.to_lowercase())) {
            // Só remove o que o próprio app escreveu e ninguém mexeu.
            if files::read_text(root, path).is_ok_and(|t| hash(&t) == w.hash) {
                std::fs::remove_file(files::resolve(root, path)?)?;
            }
        }
    }

    let mut conversations = vec![];
    for c in db.conversations(project_id)? {
        let mut msgs = db.messages(&c.id)?;
        msgs.retain(|m| m.role != "work" && !m.text.trim().is_empty());
        msgs.iter_mut().for_each(|m| m.task_id = None);
        conversations.push((c, msgs));
    }
    let snap = Snapshot {
        version: 1,
        project: db.project(project_id)?,
        memory: db.memory(project_id)?,
        items: db.memory_items(project_id)?,
        code_memory: db.memory(&code)?,
        code_items: db.memory_items(&code)?,
        records,
        base_files: db.base_files(project_id)?,
        conversations,
        written,
    };
    let json = serde_json::to_vec(&snap)?;
    let p = root.join(files::INTERNAL).join(STATE);
    if std::fs::read(&p).ok().as_ref() != Some(&json) {
        files::atomic(&p, &json)?;
    }
    Ok(())
}

/// Só entra o que mudou no arquivo em relação ao último retrato: o que a Emma mudou no banco
/// enquanto isso continua valendo.
fn pull_memory(db: &Db, pid: &str, s: &HashMap<&'static str, String>, old: Option<(&Memory, &[MemoryItem])>) -> Result<()> {
    let before = old.map(|o| o.0.clone()).unwrap_or_default();
    let mut m = db.memory(pid)?;
    let mut touched = false;
    for (title, was, slot) in [
        (SECTIONS[0], &before.where_stopped, &mut m.where_stopped),
        (SECTIONS[1], &before.status, &mut m.status),
        (SECTIONS[4], &before.work_instructions, &mut m.work_instructions),
    ] {
        if let Some(v) = s.get(title).filter(|v| v.as_str() != was.trim()) {
            *slot = v.clone();
            touched = true;
        }
    }
    if touched {
        db.save_memory(pid, &m)?;
    }
    if !s.contains_key(SECTIONS[2]) && !s.contains_key(SECTIONS[3]) {
        return Ok(());
    }
    let mut listed = vec![];
    for (title, default) in [(SECTIONS[2], false), (SECTIONS[3], true)] {
        for line in s.get(title).map(String::as_str).unwrap_or("").lines() {
            let l = line.trim();
            let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).unwrap_or(l).trim();
            let (done, text) = if let Some(t) = l.strip_prefix("[ ]") {
                (false, t)
            } else if let Some(t) = l.strip_prefix("[x]").or_else(|| l.strip_prefix("[X]")) {
                (true, t)
            } else {
                (default, l)
            };
            if !text.trim().is_empty() {
                listed.push((text.trim().to_string(), done));
            }
        }
    }
    let flat = |t: &str| t.replace('\n', " ").trim().to_string();
    let items = db.memory_items(pid)?;
    let was = old.map(|o| o.1).unwrap_or(&[]);
    for (text, done) in &listed {
        let same = was.iter().any(|i| flat(&i.text) == *text && i.done == *done);
        match items.iter().find(|i| flat(&i.text) == *text) {
            Some(i) if !same && i.done != *done => db.save_memory_item(&MemoryItem { done: *done, ..i.clone() })?,
            None if !same => {
                db.save_memory_item(&MemoryItem { id: new_id(), project_id: pid.into(), text: text.clone(), done: *done })?
            }
            _ => {}
        }
    }
    for i in was.iter().filter(|i| !listed.iter().any(|(t, _)| *t == flat(&i.text))) {
        db.soft_delete("memory_items", &i.id)?;
    }
    Ok(())
}

fn pull_records(db: &Db, pid: &str, root: &Path, old: Option<&Snapshot>) -> Result<()> {
    let none = BTreeMap::new();
    let written = old.map(|o| &o.written).unwrap_or(&none);
    let records = db.records(pid)?;
    let expected = record_paths(&records);
    let prefix = format!("{RECORDS_DIR}/");
    let found: Vec<_> = files::list(root)?.into_iter().map(|f| f.path).filter(|p| p.starts_with(&prefix)).collect();
    let mut claimed: HashSet<&str> = HashSet::new();
    let find = |id: &str| records.iter().find(|r| r.id == id);
    for path in &found {
        let Ok(text) = files::read_text(root, path) else { continue };
        let body = text.trim();
        if body.is_empty() {
            continue;
        }
        let h = hash(&text);
        if let Some(w) = written.get(path) {
            if w.hash != h {
                if let Some(r) = find(&w.id) {
                    db.save_record(&Record { content: body.into(), ..r.clone() })?;
                }
            }
            continue;
        }
        let Some((story, kind, name)) = from_path(path) else { continue };
        if let Some((_, r)) = expected.iter().find(|(p, _)| p.to_lowercase() == path.to_lowercase()) {
            // Sem retrato anterior deste arquivo: o texto da pasta vale, porque é o que ele vê.
            if r.content.trim() != body {
                db.save_record(&Record { content: body.into(), ..(*r).clone() })?;
            }
            continue;
        }
        // Arquivo renomeado ou movido de história no explorador: continua sendo a mesma ficha.
        let moved = written.iter().find(|(p, w)| w.hash == h && !found.contains(p) && !claimed.contains(w.id.as_str())).and_then(|(_, w)| find(&w.id));
        if let Some(r) = moved {
            claimed.insert(&r.id);
        }
        db.save_record(&Record {
            id: moved.map(|r| r.id.clone()).unwrap_or_else(new_id),
            project_id: pid.into(),
            story,
            kind,
            name,
            content: body.into(),
        })?;
    }
    Ok(())
}

/// Recria no banco um projeto a partir do retrato guardado na pasta. `copy` troca os
/// identificadores, para importar ao lado do original.
pub fn restore(db: &Db, mut s: Snapshot, root: &Path, copy: bool) -> Result<Project> {
    if copy {
        s.project.id = new_id();
        s.items.iter_mut().chain(&mut s.code_items).for_each(|i| i.id = new_id());
        s.records.iter_mut().for_each(|r| r.id = new_id());
        for (c, msgs) in &mut s.conversations {
            c.id = new_id();
            msgs.iter_mut().for_each(|m| m.id = new_id());
        }
    }
    let pid = s.project.id.clone();
    let profiles = db.profiles()?;
    let Some(first) = profiles.first() else { return err("Nenhuma especialidade cadastrada.") };
    let p = db.save_project(&pid, &s.project.name, &s.project.instructions, &root.to_string_lossy())?;
    let p = db.set_project_kind(&p.id, match s.project.kind.as_str() { k @ ("chat" | "code") => k, _ => "projeto" })?;
    let p = db.set_closed(&p.id, s.project.closed)?;
    db.save_memory(&pid, &s.memory)?;
    let code = crate::memory::key(&pid, "code");
    db.save_memory(&code, &s.code_memory)?;
    for i in &mut s.code_items {
        i.project_id = code.clone();
        db.save_memory_item(i)?;
    }
    for i in &mut s.items {
        i.project_id = pid.clone();
        db.save_memory_item(i)?;
    }
    for r in &mut s.records {
        r.project_id = pid.clone();
        db.save_record(r)?;
    }
    for b in &s.base_files {
        db.set_base_file(&pid, b, true)?;
    }
    // A lista vem da mais recente para a mais antiga; gravar ao contrário mantém a ordem.
    for (c, msgs) in s.conversations.iter().rev() {
        let prof = profiles.iter().find(|p| p.id == c.profile_id).unwrap_or(first);
        db.save_conversation(&c.id, &pid, &c.title, &prof.id)?;
        for m in msgs {
            db.restore_message(&Message { conversation_id: c.id.clone(), ..m.clone() })?;
        }
    }
    if copy {
        let _ = std::fs::remove_file(root.join(files::INTERNAL).join(STATE));
    }
    Ok(p)
}
