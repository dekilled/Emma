//! Memória que atravessa as conversas.
//!
//! Três alcances: a geral vale em todo lugar; a do workspace é dele e as outras conversas veem só o
//! resumo, a menos que ele esteja fechado; a do Code fica no Code, que conta para fora só o resumo.

use crate::db::{new_id, Db};
use crate::model::*;
use crate::{files, Result};
use std::path::Path;

/// Dono dos itens da memória geral.
pub const GENERAL: &str = "geral";
pub const GENERAL_FILE: &str = "Memória geral.md";
const OTHERS: usize = 15;

/// Onde a memória de uma área é guardada.
pub fn key(project_id: &str, area: &str) -> String {
    if area == "code" { format!("{project_id}:code") } else { project_id.into() }
}

pub fn clip(s: &str, n: usize) -> String {
    let s = s.trim().replace('\n', " ");
    if s.chars().count() <= n { s } else { format!("{}...", s.chars().take(n).collect::<String>()) }
}

/// O que o Code conta para fora: pronto, falta e onde parou. O detalhe técnico fica lá.
pub fn code_summary(db: &Db, project_id: &str) -> Result<String> {
    let id = key(project_id, "code");
    let m = db.memory(&id)?;
    let items = db.memory_items(&id)?;
    let last = |done: bool| {
        let v: Vec<_> = items.iter().filter(|i| i.done == done).map(|i| clip(&i.text, 80)).collect();
        v[v.len().saturating_sub(4)..].join(", ")
    };
    let parts: Vec<_> = [("pronto", last(true)), ("falta", last(false)), ("onde parou", clip(&m.where_stopped, 220))]
        .into_iter().filter(|(_, v)| !v.is_empty()).map(|(n, v)| format!("{n}: {v}")).collect();
    Ok(parts.join("; "))
}

/// Bloco do contexto: o que ela lembra de fora deste workspace.
pub fn context(db: &Db, task: &Task) -> Result<String> {
    let mut c = String::from("\n## Memória geral (vale em todas as conversas)\n");
    let general = db.memory_items(GENERAL)?;
    if general.is_empty() {
        c.push_str("(nada guardado ainda)\n");
    }
    for i in &general {
        c.push_str(&format!("- {}\n", i.text));
    }
    c.push_str("\n## Outros workspaces e conversas (resumo)\n");
    let mut all: Vec<_> = db.projects()?.into_iter().filter(|p| p.id != task.project_id).collect();
    let act: std::collections::HashMap<_, _> = db.activity()?.into_iter().collect();
    all.sort_by_key(|p| std::cmp::Reverse(act.get(&p.id).cloned().unwrap_or(p.updated_at.clone())));
    if all.is_empty() {
        c.push_str("(nenhum)\n");
    }
    for p in all.iter().take(OTHERS) {
        let what = match p.kind.as_str() { "chat" => "conversa", "code" => "workspace do Code", _ => "workspace" };
        if p.closed {
            c.push_str(&format!("- {what} \"{}\": memória fechada, só abre se ele pedir pelo nome\n", p.name));
            continue;
        }
        let m = db.memory(&p.id)?;
        c.push_str(&format!("- {what} \"{}\"", p.name));
        for (n, v) in [("status", &m.status), ("onde paramos", &m.where_stopped)] {
            if !v.trim().is_empty() {
                c.push_str(&format!("; {n}: {}", clip(v, 220)));
            }
        }
        let code = code_summary(db, &p.id)?;
        if !code.is_empty() {
            c.push_str(&format!("; no Code: {code}"));
        }
        c.push('\n');
    }
    if all.len() > OTHERS {
        c.push_str(&format!("- e mais {}. Use search_memory.\n", all.len() - OTHERS));
    }
    Ok(c)
}

/// Procura em conversas, memórias e fichas de tudo que não é fechado.
pub fn search(db: &Db, query: &str, conversation_id: &str) -> Result<(usize, String)> {
    let words: Vec<String> = query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(str::to_string).collect();
    if words.is_empty() {
        return crate::err("Diga uma ou mais palavras para procurar.");
    }
    let hit = |t: &str| { let t = t.to_lowercase(); words.iter().any(|w| t.contains(w.as_str())) };
    let mut out = vec![];
    for p in db.projects()?.into_iter().filter(|p| !p.closed) {
        let m = db.memory(&p.id)?;
        let mut found: Vec<String> = [m.status, m.where_stopped, m.work_instructions].into_iter().filter(|t| hit(t)).map(|t| clip(&t, 400)).collect();
        found.extend(db.memory_items(&p.id)?.into_iter().filter(|i| hit(&i.text)).map(|i| format!("{}: {}", if i.done { "feito" } else { "pendente" }, i.text)));
        found.extend(db.records(&p.id)?.into_iter().filter(|r| hit(&r.name) || hit(&r.content)).map(|r| format!("ficha {} ({}): {}", r.name, r.kind, clip(&r.content, 400))));
        out.extend(found.into_iter().take(8).map(|t| format!("[{}] {t}", p.name)));
    }
    for (project, at, role, text) in db.search_messages(&words, conversation_id)? {
        let who = if role == "user" { "ele" } else { "você" };
        out.push(format!("[{project}, {}] {who}: {}", at.get(..10).unwrap_or(""), clip(&text, 400)));
    }
    let n = out.len();
    out.truncate(40);
    Ok((n, if n == 0 { "Nada encontrado nas conversas e memórias abertas.".into() } else { out.join("\n") }))
}

/// Guarda e esquece itens da memória geral. Devolve quantos de cada.
pub fn remember(db: &Db, add: &[String], forget: &[String]) -> Result<(usize, usize)> {
    let old = db.memory_items(GENERAL)?;
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let (mut n, mut gone) = (0, 0);
    for i in old.iter().filter(|i| forget.iter().any(|f| same(f, &i.text))) {
        db.soft_delete("memory_items", &i.id)?;
        gone += 1;
    }
    for t in add.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if !old.iter().any(|i| same(t, &i.text)) {
            db.save_memory_item(&MemoryItem { id: new_id(), project_id: GENERAL.into(), text: t.into(), done: false })?;
            n += 1;
        }
    }
    Ok((n, gone))
}

/// Cópia em markdown ao lado dos projetos: é dela que a memória volta quando o app é reinstalado.
pub fn sync_file(db: &Db, dir: &Path) -> Result<()> {
    let path = dir.join(GENERAL_FILE);
    let now = db.memory_items(GENERAL)?;
    let known = db.setting("general_memory")?.is_some();
    if now.is_empty() && !known {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let items: Vec<String> = text.lines().filter_map(|l| l.trim().strip_prefix("- ")).map(str::to_string).collect();
        if !items.is_empty() {
            remember(db, &items, &[])?;
        }
        return Ok(());
    }
    db.set_setting("general_memory", "1")?;
    let text = format!("# Memória geral\n\n{}\n", now.iter().map(|i| format!("- {}", i.text.replace('\n', " "))).collect::<Vec<_>>().join("\n"));
    if std::fs::read_to_string(&path).ok().as_deref() != Some(&text) {
        files::atomic(&path, text.as_bytes())?;
    }
    Ok(())
}
