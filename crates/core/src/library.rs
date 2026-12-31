//! Biblioteca: tudo que existe nos projetos e nas conversas, em uma lista só.

use crate::{files, keys, media, mirror, Engine, Result};
use serde::Serialize;

const MAX: usize = 400;

#[derive(Serialize)]
pub struct Item {
    pub project_id: String,
    pub project: String,
    pub path: String,
    /// app, texto, imagem ou arquivo
    pub kind: &'static str,
    pub title: String,
    /// Começo do texto, para a miniatura.
    pub excerpt: String,
    pub size: u64,
    /// Milissegundos desde 1970.
    pub at: u64,
}

pub fn list(e: &Engine) -> Result<Vec<Item>> {
    let mut out = vec![];
    for p in e.db.projects()? {
        // Pasta que sumiu não esconde o resto da biblioteca.
        let Ok(root) = e.root(&p.id) else { continue };
        let all = files::list(&root)?;
        let lower = |s: &str| s.to_lowercase();
        // O que está na pasta de um app faz parte dele e não vira item separado.
        let apps: Vec<String> = all.iter().filter_map(|f| lower(&f.path).strip_suffix("index.html").map(str::to_string)).collect();
        let outer = |d: &str| !apps.iter().any(|a| a != d && d.starts_with(a.as_str()));
        for f in &all {
            if mirror::is_mirror(&f.path) {
                continue;
            }
            let (low, name) = (lower(&f.path), f.path.rsplit('/').next().unwrap_or(&f.path));
            let app = low.strip_suffix("index.html").is_some_and(outer);
            let text = [".md", ".markdown", ".txt"].iter().any(|x| low.ends_with(x));
            // O que ele anexou é dele, mesmo quando o projeto inteiro é um app.
            let sent = f.path.starts_with(&format!("{}/", media::DIR));
            // Texto solto ao lado de um app na raiz do projeto ainda é um texto dele.
            if !app && !sent && apps.iter().any(|a| low.starts_with(a.as_str())) && !(text && apps.iter().all(|a| a.is_empty())) {
                continue;
            }
            let meta = std::fs::metadata(root.join(&f.path));
            let at = meta.and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
            let title = match f.path.rsplit('/').nth(1) {
                Some(dir) if app => dir.to_string(),
                None if app => p.name.clone(),
                _ => name.to_string(),
            };
            out.push(Item {
                project_id: p.id.clone(),
                project: p.name.clone(),
                path: f.path.clone(),
                kind: if app { "app" } else if text { "texto" } else if media::is_image(&low) { "imagem" } else { "arquivo" },
                title,
                excerpt: String::new(),
                size: f.size,
                at: at.unwrap_or(0),
            });
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.at));
    out.truncate(MAX);
    for i in out.iter_mut().filter(|i| i.kind == "texto" && i.size < 2_000_000) {
        if let Ok(t) = e.root(&i.project_id).and_then(|r| files::read_text(&r, &i.path)) {
            if !keys::holds_key(&t) {
                i.excerpt = t.chars().take(320).collect();
            }
        }
    }
    Ok(out)
}
