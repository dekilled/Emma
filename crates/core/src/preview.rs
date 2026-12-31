//! Entrega os arquivos de um app web do projeto para a prévia em tela cheia.
//!
//! A prévia roda isolada: sem acesso à tela, às chaves nem aos outros arquivos do projeto.
//! Por isso o `localStorage` dela é emulado e fica guardado em `.lumna/previa.json`.

use crate::{err, files, Result};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

const DATA: &str = "previa.json";
const DATA_MAX: usize = 5_000_000;

#[derive(Clone)]
pub struct Site {
    pub root: PathBuf,
    /// Pasta do arquivo HTML aberto. Nada fora dela é entregue.
    pub dir: PathBuf,
}

pub struct Page {
    pub status: u16,
    pub mime: &'static str,
    pub body: Vec<u8>,
}

/// Prepara a prévia de um HTML e devolve o nome dele dentro da pasta.
pub fn open(root: &Path, path: &str) -> Result<(Site, String)> {
    let p = files::resolve(root, path)?;
    if !p.is_file() {
        return err(format!("O arquivo \"{path}\" não existe."));
    }
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let dir = p.parent().unwrap_or(root).to_path_buf();
    Ok((Site { root: root.into(), dir }, name))
}

pub fn save(root: &Path, data: &Value) -> Result<()> {
    if !data.is_object() {
        return err("Dados da prévia inválidos.");
    }
    let b = serde_json::to_vec(data)?;
    if b.len() > DATA_MAX {
        return err("O app da prévia tentou guardar mais de 5 MB.");
    }
    files::atomic(&root.join(files::INTERNAL).join(DATA), &b)
}

/// `trial` abre com o teste do app: toca nos botões e conta o que quebrou.
pub fn serve(site: Option<&Site>, url_path: &str, trial: bool) -> Page {
    let missing = || Page { status: 404, mime: "text/plain; charset=utf-8", body: "Arquivo não encontrado".into() };
    let Some(site) = site else { return missing() };
    let path = decode(url_path);
    let path = path.trim_start_matches('/');
    let file = match files::resolve(&site.dir, if path.is_empty() { "index.html" } else { path }) {
        Ok(p) if p.is_dir() => p.join("index.html"),
        // Rotas do próprio app, como /tarefas/3, voltam para a página inicial.
        Ok(p) if !p.exists() && p.extension().is_none() => site.dir.join("index.html"),
        Ok(p) => p,
        Err(_) => return missing(),
    };
    let Ok(body) = std::fs::read(&file) else { return missing() };
    let mime = mime(&file);
    let body = if mime.starts_with("text/html") { inject(&String::from_utf8_lossy(&body), &site.root, trial).into_bytes() } else { body };
    Page { status: 200, mime, body }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" | "webmanifest" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn inject(html: &str, root: &Path, trial: bool) -> String {
    let data = std::fs::read(root.join(files::INTERNAL).join(DATA))
        .ok()
        .and_then(|b| serde_json::from_slice::<Map<String, Value>>(&b).ok())
        .unwrap_or_default();
    // "<" escapado: um valor guardado não pode fechar o script.
    let data = Value::Object(data).to_string().replace('<', "\\u003c");
    let check = if trial { include_str!("preview-check.js") } else { "" };
    let script = format!("<script>{}\n{check}</script>", include_str!("preview.js").replace("__DADOS__", &data));
    let html = &readable_errors(html);
    // to_ascii_lowercase mantém os índices iguais aos do texto original.
    let low = html.to_ascii_lowercase();
    let after = |tag: &str| {
        low.match_indices(tag).find_map(|(i, _)| {
            let next = low[i + tag.len()..].chars().next()?;
            (next == '>' || next.is_whitespace()).then(|| low[i..].find('>').map(|e| i + e + 1)).flatten()
        })
    };
    let at = after("<head").or_else(|| after("<html")).or_else(|| after("<!doctype")).unwrap_or(0);
    format!("{}{script}{}", &html[..at], &html[at..])
}

/// Sem `crossorigin`, a origem nula da prévia faz o navegador trocar qualquer erro por "Script error.".
fn readable_errors(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    let (mut out, mut from) = (String::new(), 0);
    for (i, _) in low.match_indices("<script") {
        let start = i + "<script".len();
        let Some(tag) = low[start..].find('>').map(|e| &low[start..start + e]) else { break };
        if tag.starts_with(char::is_whitespace) && tag.contains("src=") && !tag.contains("crossorigin") && !tag.contains("//") {
            out.push_str(&html[from..start]);
            out.push_str(" crossorigin");
            from = start;
        }
    }
    out + &html[from..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrega_so_a_pasta_do_app() {
        let t = tempfile::tempdir().unwrap();
        let w = |p: &str, c: &str| files::write_bytes(t.path(), p, c.as_bytes()).unwrap();
        w("segredo.md", "não");
        w("app/index.html", "<!doctype html><html><header>x</header><head lang=\"a\"><script src=\"js/a.js\"></script><script src=\"https://cdn.exemplo/x.js\"></script></head></html>");
        w("app/js/a b.js", "1");
        save(t.path(), &serde_json::json!({"nota": "</script><b>"})).unwrap();
        let (site, name) = open(t.path(), "app/index.html").unwrap();
        assert_eq!(name, "index.html");
        let s = Some(&site);
        let html = String::from_utf8(serve(s, "/", false).body).unwrap();
        assert!(html.contains("<head lang=\"a\"><script>") && !html.contains("</script><b>"), "{html}");
        assert!(html.contains("<script crossorigin src=\"js/a.js\">") && html.contains("<script src=\"https:"), "{html}");
        assert_eq!(serve(s, "/js/a%20b.js", false).body, b"1");
        let tested = String::from_utf8(serve(s, "/", true).body).unwrap();
        assert!(tested.contains("checked: done.size") && !html.contains("checked: done.size"), "só o teste toca nos botões");
        assert_eq!(serve(s, "/tarefas/3", false).status, 200);
        for bad in ["/../segredo.md", "/%2e%2e/segredo.md", "/.lumna/previa.json", "/nada.js"] {
            assert_eq!(serve(s, bad, false).status, 404, "{bad}");
        }
        assert_eq!(serve(None, "/", false).status, 404);
    }
}
