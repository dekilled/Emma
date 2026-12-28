//! Git do projeto, sem depender de um git instalado (no Android não existe um).
//!
//! O app só entra no commit com o que o trabalho gravou: o que a pessoa mudou por conta própria
//! fica à espera do pedido dela.

use crate::{err, files, keys, media, mirror, Error, Result};
use git2::{Diff, DiffOptions, IndexAddOption, Repository, RepositoryInitOptions, Signature, Status, StatusOptions};
use serde::Serialize;
use std::path::Path;
use std::sync::Once;

/// Marca os repositórios criados aqui. Num repositório que já era da pessoa, só a área Code grava.
const OURS: &str = "lumna.automatico";
const MAX_LINES: usize = 4000;

impl From<git2::Error> for Error {
    fn from(e: git2::Error) -> Self {
        Error(format!("Erro no git: {}", e.message()))
    }
}

#[derive(Serialize, Debug)]
pub struct Change {
    pub path: String,
    /// novo, mudou ou saiu
    pub status: &'static str,
    pub added: usize,
    pub removed: usize,
    /// Trechos: ("+", "-", " " ou "@", texto).
    pub lines: Vec<(char, String)>,
    pub cut: bool,
}

#[derive(Serialize, Debug)]
pub struct Commit {
    pub id: String,
    pub title: String,
    pub body: String,
    pub author: String,
    pub at: i64,
}

fn open(root: &Path) -> Option<Repository> {
    static ONCE: Once = Once::new();
    // Na pasta pública do Android os arquivos pertencem ao sistema, e o git recusaria o próprio repositório.
    ONCE.call_once(|| unsafe {
        let _ = git2::opts::set_verify_owner_validation(false);
    });
    Repository::open(root).ok()
}

pub fn exists(root: &Path) -> bool {
    open(root).is_some()
}

pub fn ours(root: &Path) -> bool {
    open(root).and_then(|r| r.config().ok()?.get_bool(OURS).ok()).unwrap_or(false)
}

/// Cria o repositório, se faltar, com o que já existe na pasta como ponto de partida.
pub fn ensure(root: &Path) -> Result<()> {
    if exists(root) {
        return Ok(());
    }
    let repo = Repository::init_opts(root, RepositoryInitOptions::new().initial_head("main")?)?;
    let mut c = repo.config()?;
    c.set_bool(OURS, true)?;
    c.set_bool("core.filemode", false)?;
    c.set_bool("core.autocrlf", false)?;
    let skip = format!("/{}/\n/{}/\n/{}/\n/{}\n/{}\n.lumna-tmp-*\nnode_modules/\ntarget/\n", files::INTERNAL, media::DIR, mirror::RECORDS_DIR, mirror::MEMORY_FILE, mirror::CODE_FILE);
    let info = repo.path().join("info");
    std::fs::create_dir_all(&info)?;
    std::fs::write(info.join("exclude"), skip)?;
    commit(root, None, "Como o projeto estava", "")?;
    Ok(())
}

fn secret(root: &Path, path: &str) -> bool {
    files::read_text(root, path).is_ok_and(|t| keys::holds_key(&t))
}

/// Grava uma versão com os caminhos dados, ou com tudo. `None` quando não há nada novo.
pub fn commit(root: &Path, only: Option<&[String]>, title: &str, body: &str) -> Result<Option<Commit>> {
    let Some(repo) = open(root) else { return err("Este projeto ainda não tem git.") };
    let mut index = repo.index()?;
    match only {
        Some(paths) => {
            for p in paths.iter().filter(|p| !secret(root, p)) {
                if root.join(p).is_file() {
                    if !repo.is_path_ignored(p)? {
                        index.add_path(Path::new(p))?;
                    }
                } else if index.get_path(Path::new(p), 0).is_some() {
                    index.remove_path(Path::new(p))?;
                }
            }
        }
        None => {
            // 1 pula o arquivo: chave de API não entra no histórico.
            let mut pick = |p: &Path, _: &[u8]| i32::from(secret(root, &p.to_string_lossy()));
            index.add_all(["*"], IndexAddOption::DEFAULT, Some(&mut pick))?;
            index.update_all(["*"], Some(&mut pick))?;
        }
    }
    index.write()?;
    let tree = repo.find_tree(index.write_tree()?)?;
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let same = match &parent {
        Some(p) => p.tree_id() == tree.id(),
        None => tree.is_empty(),
    };
    if same {
        return Ok(None);
    }
    let who = Signature::now("Emma", "emma@lumna.invalid")?;
    let title: String = title.lines().next().unwrap_or("").trim().chars().take(72).collect();
    let title = if title.is_empty() { "Mudanças do projeto".into() } else { title };
    let message = if body.trim().is_empty() { title } else { format!("{title}\n\n{}\n", body.trim()) };
    let id = repo.commit(Some("HEAD"), &who, &who, &message, &tree, &parent.iter().collect::<Vec<_>>())?;
    let c = repo.find_commit(id)?;
    Ok(Some(info(&c)))
}

fn info(c: &git2::Commit) -> Commit {
    let text = String::from_utf8_lossy(c.message_bytes()).to_string();
    let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
    Commit {
        id: c.id().to_string(),
        title: title.trim().into(),
        body: body.trim().into(),
        author: String::from_utf8_lossy(c.author().name_bytes()).into(),
        at: c.time().seconds(),
    }
}

/// Ramo atual, últimas versões e o que ainda não entrou em nenhuma.
pub fn state(root: &Path) -> Result<serde_json::Value> {
    let Some(repo) = open(root) else { return Ok(serde_json::Value::Null) };
    let head = repo.head().ok();
    let branch = head.as_ref().map(|h| String::from_utf8_lossy(h.shorthand_bytes()).to_string());
    let mut commits = vec![];
    if head.is_some() {
        let mut walk = repo.revwalk()?;
        walk.push_head()?;
        for id in walk.take(100) {
            commits.push(info(&repo.find_commit(id?)?));
        }
    }
    let mut o = StatusOptions::new();
    o.include_untracked(true).recurse_untracked_dirs(true);
    let mut dirty = vec![];
    for s in repo.statuses(Some(&mut o))?.iter() {
        if !s.status().contains(Status::IGNORED) {
            dirty.push(String::from_utf8_lossy(s.path_bytes()).to_string());
        }
    }
    Ok(serde_json::json!({"branch": branch.unwrap_or_else(|| "main".into()), "commits": commits, "dirty": dirty}))
}

/// Diferenças de um commit, ou do que ainda não foi gravado quando `id` é vazio.
pub fn diff(root: &Path, id: &str) -> Result<Vec<Change>> {
    let Some(repo) = open(root) else { return err("Este projeto ainda não tem git.") };
    let mut o = DiffOptions::new();
    o.include_untracked(true).recurse_untracked_dirs(true).show_untracked_content(true).context_lines(3);
    let diff = if id.is_empty() {
        let tree = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
        repo.diff_tree_to_workdir_with_index(tree.as_ref(), Some(&mut o))?
    } else {
        let c = repo.find_commit(git2::Oid::from_str(id)?)?;
        let old = c.parent(0).ok().map(|p| p.tree()).transpose()?;
        repo.diff_tree_to_tree(old.as_ref(), Some(&c.tree()?), Some(&mut o))?
    };
    changes(&diff)
}

fn changes(diff: &Diff) -> Result<Vec<Change>> {
    let out = std::cell::RefCell::new(Vec::<Change>::new());
    diff.foreach(
        &mut |d, _| {
            let f = if d.status() == git2::Delta::Deleted { d.old_file() } else { d.new_file() };
            out.borrow_mut().push(Change {
                path: f.path().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default(),
                status: match d.status() {
                    git2::Delta::Added | git2::Delta::Untracked => "novo",
                    git2::Delta::Deleted => "saiu",
                    _ => "mudou",
                },
                added: 0,
                removed: 0,
                lines: vec![],
                cut: false,
            });
            true
        },
        None,
        Some(&mut |_, h| {
            if let Some(c) = out.borrow_mut().last_mut().filter(|c| c.lines.len() < MAX_LINES) {
                c.lines.push(('@', format!("Linha {}", h.new_start().max(1))));
            }
            true
        }),
        Some(&mut |_, _, l| {
            if let Some(c) = out.borrow_mut().last_mut() {
                match l.origin() {
                    '+' => c.added += 1,
                    '-' => c.removed += 1,
                    ' ' => {}
                    _ => return true,
                }
                if c.lines.len() < MAX_LINES {
                    c.lines.push((l.origin(), String::from_utf8_lossy(l.content()).trim_end_matches(['\n', '\r']).to_string()));
                } else {
                    c.cut = true;
                }
            }
            true
        }),
    )?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grava_so_o_pedido_e_mostra_as_diferencas() {
        let t = tempfile::tempdir().unwrap();
        let w = |p: &str, s: &str| files::write_bytes(t.path(), p, s.as_bytes()).unwrap();
        w("a.txt", "um\ndois\n");
        w("Memória do projeto.md", "x");
        w("chave.md", "- Provedor: Anthropic\n- Chave de API: sk-ant-segredo-0123456789\n");
        ensure(t.path()).unwrap();
        assert!(ours(t.path()));
        w("a.txt", "um\ntrês\n");
        w("meu.txt", "mexi sozinho");
        let c = commit(t.path(), Some(&["a.txt".into()]), "Troca dois por três", "Porque sim.").unwrap().unwrap();
        assert!(commit(t.path(), Some(&["a.txt".into()]), "De novo", "").unwrap().is_none());
        let d = diff(t.path(), &c.id).unwrap();
        assert_eq!((d.len(), d[0].path.as_str(), d[0].added, d[0].removed), (1, "a.txt", 1, 1));
        assert!(d[0].lines.contains(&('+', "três".into())) && d[0].lines.contains(&('-', "dois".into())));
        let s = state(t.path()).unwrap();
        assert_eq!(s["branch"], "main");
        assert_eq!(s["commits"].as_array().unwrap().len(), 2);
        let mut dirty: Vec<_> = s["dirty"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        dirty.sort();
        assert_eq!(dirty, ["chave.md", "meu.txt"], "memória fora do git, chave nunca gravada");
        std::fs::remove_file(t.path().join("a.txt")).unwrap();
        let c = commit(t.path(), None, "Tudo", "").unwrap().unwrap();
        let d = diff(t.path(), &c.id).unwrap();
        assert_eq!(d.iter().map(|c| (c.path.as_str(), c.status)).collect::<Vec<_>>(), [("a.txt", "saiu"), ("meu.txt", "novo")]);
    }
}
