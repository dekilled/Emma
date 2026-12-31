//! Git do projeto, sem depender de um git instalado (no Android não existe um).
//!
//! O app só entra no commit com o que o trabalho gravou: o que a pessoa mudou por conta própria
//! fica à espera do pedido dela.

use crate::{err, files, keys, media, mirror, Error, Result};
use git2::build::{CheckoutBuilder, RepoBuilder};
use git2::{Cred, Diff, DiffOptions, FetchOptions, IndexAddOption, ProxyOptions, PushOptions, RemoteCallbacks, Repository, RepositoryInitOptions, Signature, Status, StatusOptions};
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

/// Ajustes do libgit2 que valem para o app inteiro, antes do primeiro uso.
fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Na pasta pública do Android os arquivos pertencem ao sistema, e o git recusaria o próprio repositório.
        unsafe {
            let _ = git2::opts::set_verify_owner_validation(false);
            // Sem prazo, uma rede que emudece deixa a importação girando para sempre.
            let _ = git2::opts::set_server_connect_timeout_in_milliseconds(20_000);
            let _ = git2::opts::set_server_timeout_in_milliseconds(60_000);
        }
        // O OpenSSL embutido no Android não conhece as raízes do sistema: usa as mesmas do cliente HTTP.
        #[cfg(target_os = "android")]
        trust(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().map(|c| c.as_ref()));
    });
}

/// Põe certificados na loja do libgit2 e devolve quantos entraram. A opção recebe um X509 já montado:
/// entregar os bytes DER direto lê memória inválida e derruba o app inteiro, sem erro na tela.
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
fn trust<'a>(certs: impl Iterator<Item = &'a [u8]>) -> usize {
    use std::os::raw::{c_int, c_long};
    certs
        .filter(|der| unsafe {
            let mut at = der.as_ptr();
            let cert = openssl_sys::d2i_X509(std::ptr::null_mut(), &mut at, der.len() as c_long);
            if cert.is_null() {
                return false;
            }
            let done = libgit2_sys::git_libgit2_opts(libgit2_sys::GIT_OPT_ADD_SSL_X509_CERT as c_int, cert);
            // A loja guarda a própria referência.
            openssl_sys::X509_free(cert);
            done == 0
        })
        .count()
}

fn open(root: &Path) -> Option<Repository> {
    setup();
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
    Ok(serde_json::json!({
        "branch": branch.unwrap_or_else(|| "main".into()),
        "commits": commits,
        "dirty": dirty,
        "remote": remote_info(&repo),
    }))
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


/// Credencial HTTPS do remoto. O token fica no cofre do app, nunca no `.git/config`.
#[derive(Clone, Default)]
pub struct Credential {
    pub username: String,
    pub token: String,
}

fn validate_url(url: &str) -> Result<String> {
    let mut url = url.trim().trim_end_matches('/').to_string();
    // Copiado da barra do navegador, o endereço costuma vir sem o começo.
    if ["github.com/", "gitlab.com/", "bitbucket.org/", "codeberg.org/", "www.github.com/"].iter().any(|h| url.starts_with(h)) {
        url = format!("https://{url}");
    }
    if url.is_empty() {
        return err("Cole o endereço do repositório.");
    }
    if url.contains(char::is_whitespace) {
        return err("O endereço do repositório tem espaço. Confira e cole de novo.");
    }
    // Token embutido vazaria para o .git/config, para a tela e para qualquer cópia da pasta.
    if let Some(rest) = url.split("://").nth(1) {
        if rest.split('/').next().is_some_and(|host| host.contains('@')) {
            return err("Não cole o token dentro do endereço. Cole só o endereço e ponha o token no campo próprio.");
        }
    }
    let windows_path = url.len() > 2 && url.as_bytes()[1] == b':' && matches!(url.as_bytes()[2], b'/' | b'\\');
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("file://") || url.starts_with('/') || windows_path) {
        return err("Use o endereço HTTPS do repositório, por exemplo https://github.com/voce/projeto.git.");
    }
    Ok(url)
}

fn validate_branch(branch: &str) -> Result<String> {
    let branch = branch.trim().trim_start_matches("refs/heads/").to_string();
    if branch.is_empty() {
        return err("Diga o nome do ramo.");
    }
    if branch.contains(char::is_whitespace) || branch.contains("..") || branch.starts_with('-') {
        return err("Esse nome de ramo não vale no Git.");
    }
    Ok(branch)
}

fn callbacks<'a>(cred: &'a Credential) -> RemoteCallbacks<'a> {
    setup();
    let mut cb = RemoteCallbacks::new();
    let attempts = std::rc::Rc::new(std::cell::Cell::new(0));
    cb.credentials(move |_url, username_from_url, _allowed| {
        attempts.set(attempts.get() + 1);
        if attempts.get() > 2 {
            return Err(git2::Error::from_str("O remoto recusou o token. Confira se ele ainda vale e tem permissão neste repositório."));
        }
        if cred.token.trim().is_empty() {
            return Err(git2::Error::from_str("O repositório pediu autenticação. Cole um token de acesso no campo próprio."));
        }
        let username = if !cred.username.trim().is_empty() {
            cred.username.trim()
        } else {
            username_from_url.unwrap_or("x-access-token")
        };
        Cred::userpass_plaintext(username, cred.token.trim())
    });
    cb
}

fn current_branch(repo: &Repository) -> Option<String> {
    repo.head().ok().and_then(|h| h.shorthand().ok().map(str::to_string))
}

fn upstream_name(repo: &Repository, branch: &str) -> Option<String> {
    repo.find_branch(branch, git2::BranchType::Local)
        .ok()
        .and_then(|b| b.upstream().ok())
        .and_then(|u| u.get().shorthand().ok().map(str::to_string))
}

fn remote_info(repo: &Repository) -> serde_json::Value {
    let Ok(remote) = repo.find_remote("origin") else {
        return serde_json::Value::Null;
    };
    let branch = current_branch(repo).unwrap_or_else(|| "main".into());
    let upstream = upstream_name(repo, &branch);
    let (ahead, behind) = match (repo.head().ok().and_then(|h| h.target()), upstream.as_deref()) {
        (Some(local), Some(up)) => repo
            .find_reference(&format!("refs/remotes/{up}"))
            .ok()
            .and_then(|r| r.target())
            .and_then(|remote| repo.graph_ahead_behind(local, remote).ok())
            .unwrap_or((0, 0)),
        _ => (0, 0),
    };
    let username = repo.config().ok().and_then(|c| c.get_string("lumna.username").ok()).unwrap_or_default();
    serde_json::json!({
        "name": "origin",
        "url": remote.url().unwrap_or_default(),
        "branch": branch,
        "upstream": upstream,
        "ahead": ahead,
        "behind": behind,
        "username": username,
    })
}

fn dirty_paths(repo: &Repository) -> Result<Vec<String>> {
    let mut o = StatusOptions::new();
    o.include_untracked(true).recurse_untracked_dirs(true);
    let mut dirty = vec![];
    for s in repo.statuses(Some(&mut o))?.iter() {
        if s.status().contains(Status::IGNORED) {
            continue;
        }
        let path = String::from_utf8_lossy(s.path_bytes()).replace('\\', "/");
        // Espelho e área interna do app não são trabalho da pessoa esperando commit.
        if path == mirror::MEMORY_FILE
            || path == mirror::CODE_FILE
            || path.starts_with(&format!("{}/", mirror::RECORDS_DIR))
            || path.starts_with(&format!("{}/", files::INTERNAL))
            || path.starts_with(&format!("{}/", media::DIR))
        {
            continue;
        }
        dirty.push(path);
    }
    Ok(dirty)
}

fn set_upstream(repo: &Repository, branch: &str) -> Result<()> {
    let upstream = format!("origin/{branch}");
    if repo.find_reference(&format!("refs/remotes/{upstream}")).is_ok() {
        if let Ok(mut local) = repo.find_branch(branch, git2::BranchType::Local) {
            local.set_upstream(Some(&upstream))?;
        }
    }
    Ok(())
}

fn fetch_repo(repo: &Repository, cred: &Credential) -> Result<()> {
    let mut remote = repo.find_remote("origin").map_err(|_| Error("Este projeto ainda não está conectado a um repositório.".into()))?;
    let mut opts = FetchOptions::new();
    opts.remote_callbacks(callbacks(cred));
    let mut proxy = ProxyOptions::new();
    proxy.auto();
    opts.proxy_options(proxy);
    remote.fetch(&[] as &[&str], Some(&mut opts), None)?;
    Ok(())
}

/// Conecta a pasta a um repositório remoto e busca o estado dele, sem mexer nos arquivos.
pub fn connect(root: &Path, url: &str, branch: &str, cred: &Credential) -> Result<serde_json::Value> {
    let url = validate_url(url)?;
    if !exists(root) {
        ensure(root)?;
    }
    let repo = open(root).ok_or_else(|| Error("Não consegui abrir o git deste projeto.".into()))?;
    match repo.find_remote("origin") {
        Ok(_) => repo.remote_set_url("origin", &url)?,
        Err(_) => {
            repo.remote("origin", &url)?;
        }
    }
    if !cred.username.trim().is_empty() {
        repo.config()?.set_str("lumna.username", cred.username.trim())?;
    }
    fetch_repo(&repo, cred)?;
    let branch = if branch.trim().is_empty() {
        current_branch(&repo).unwrap_or_else(|| "main".into())
    } else {
        validate_branch(branch)?
    };
    set_upstream(&repo, &branch)?;
    state(root)
}

/// Clona um repositório para uma pasta nova.
pub fn clone(url: &str, path: &Path, branch: &str, cred: &Credential) -> Result<()> {
    let url = validate_url(url)?;
    let mut opts = FetchOptions::new();
    opts.remote_callbacks(callbacks(cred));
    let mut proxy = ProxyOptions::new();
    proxy.auto();
    opts.proxy_options(proxy);
    let mut builder = RepoBuilder::new();
    builder.fetch_options(opts);
    let branch = if branch.trim().is_empty() { String::new() } else { validate_branch(branch)? };
    if !branch.is_empty() {
        builder.branch(&branch)?;
    }
    builder.remote_create(|repo, name, url| {
        if let Ok(mut c) = repo.config() {
            let _ = c.set_bool("core.filemode", false);
            let _ = c.set_bool("core.autocrlf", false);
        }
        repo.remote(name, url)
    });
    let repo = builder.clone(&url, path)?;
    let mut c = repo.config()?;
    c.set_bool("core.filemode", false)?;
    c.set_bool("core.autocrlf", false)?;
    if !cred.username.trim().is_empty() {
        c.set_str("lumna.username", cred.username.trim())?;
    }
    let info = repo.path().join("info");
    std::fs::create_dir_all(&info)?;
    let skip = format!("/{}/\n/{}/\n/{}/\n/{}\n/{}\n.lumna-tmp-*\n", files::INTERNAL, media::DIR, mirror::RECORDS_DIR, mirror::MEMORY_FILE, mirror::CODE_FILE);
    std::fs::write(info.join("exclude"), skip)?;
    Ok(())
}

/// Busca o remoto e atualiza os números de à frente/atrás, sem tocar nos arquivos.
pub fn fetch(root: &Path, cred: &Credential) -> Result<serde_json::Value> {
    let repo = open(root).ok_or_else(|| Error("Este projeto ainda não tem git.".into()))?;
    fetch_repo(&repo, cred)?;
    if let Some(branch) = current_branch(&repo) {
        set_upstream(&repo, &branch)?;
    }
    state(root)
}

/// Traz o remoto para a pasta: avanço direto quando dá, merge quando os dois lados andaram.
/// Conflito não é resolvido no escuro: nada é gravado e os arquivos em conflito são nomeados.
pub fn pull(root: &Path, cred: &Credential) -> Result<serde_json::Value> {
    let repo = open(root).ok_or_else(|| Error("Este projeto ainda não tem git.".into()))?;
    let dirty = dirty_paths(&repo)?;
    if !dirty.is_empty() {
        return err(format!(
            "Tem mudança sem commit em {} arquivo(s), começando por {}. Faça o commit ou desfaça antes de puxar, para nada seu se perder.",
            dirty.len(),
            dirty[0]
        ));
    }
    fetch_repo(&repo, cred)?;
    let branch = current_branch(&repo).unwrap_or_else(|| "main".into());
    set_upstream(&repo, &branch)?;
    let upstream_ref = format!("refs/remotes/origin/{branch}");
    let upstream = repo
        .find_reference(&upstream_ref)
        .map_err(|_| Error(format!("O remoto não tem o ramo {branch}.")))?
        .peel_to_commit()?;
    let local = repo.head().ok().and_then(|h| h.peel_to_commit().ok());

    let checkout = |repo: &Repository, commit: &git2::Commit| -> Result<()> {
        let object = commit.as_object();
        repo.checkout_tree(object, Some(CheckoutBuilder::new().safe()))?;
        repo.set_head(&format!("refs/heads/{branch}"))?;
        repo.index()?.read(true)?;
        Ok(())
    };

    match local {
        None => {
            repo.branch(&branch, &upstream, false)?;
            checkout(&repo, &upstream)?;
        }
        Some(local) if local.id() == upstream.id() => {}
        Some(local) if repo.graph_descendant_of(upstream.id(), local.id())? => {
            // Avanço direto: só o remoto andou.
            checkout(&repo, &upstream)?;
            repo.find_reference(&format!("refs/heads/{branch}"))?.set_target(upstream.id(), "pull")?;
            repo.index()?.read(true)?;
        }
        Some(local) if repo.graph_descendant_of(local.id(), upstream.id())? => {
            // Só este aparelho andou: nada para trazer.
        }
        Some(local) => {
            let base = repo.merge_base(local.id(), upstream.id())?;
            let base_tree = repo.find_commit(base)?.tree()?;
            let mut index = repo.merge_trees(&base_tree, &local.tree()?, &upstream.tree()?, None)?;
            if index.has_conflicts() {
                let mut paths: Vec<String> = index
                    .conflicts()?
                    .flatten()
                    .filter_map(|c| c.our.or(c.their).or(c.ancestor))
                    .map(|e| String::from_utf8_lossy(&e.path).replace('\\', "/"))
                    .collect();
                paths.sort();
                paths.dedup();
                return err(format!(
                    "Os dois lados mexeram nos mesmos lugares: {}. Nada foi gravado. Resolva no computador ou peça para a Emma juntar com calma.",
                    paths.join(", ")
                ));
            }
            let tree_id = index.write_tree_to(&repo)?;
            let tree = repo.find_tree(tree_id)?;
            let who = Signature::now("Emma", "emma@lumna.invalid")?;
            let merge_id = repo.commit(
                None,
                &who,
                &who,
                &format!("Junta origin/{branch}"),
                &tree,
                &[&local, &upstream],
            )?;
            let merge = repo.find_commit(merge_id)?;
            checkout(&repo, &merge)?;
            repo.find_reference(&format!("refs/heads/{branch}"))?.set_target(merge_id, "pull")?;
            repo.index()?.read(true)?;
        }
    }
    set_upstream(&repo, &branch)?;
    state(root)
}

/// Manda os commits deste aparelho para o remoto. Mudança sem commit não vai junto.
pub fn push(root: &Path, cred: &Credential) -> Result<serde_json::Value> {
    let repo = open(root).ok_or_else(|| Error("Este projeto ainda não tem git.".into()))?;
    let branch = current_branch(&repo).ok_or_else(|| Error("Este projeto ainda não tem nenhum commit para enviar.".into()))?;
    let mut remote = repo.find_remote("origin").map_err(|_| Error("Este projeto ainda não está conectado a um repositório.".into()))?;
    let mut cb = callbacks(cred);
    let rejected = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let seen = rejected.clone();
    cb.push_update_reference(move |name, status| {
        if let Some(message) = status {
            seen.borrow_mut().push(format!("{name}: {message}"));
        }
        Ok(())
    });
    let mut opts = PushOptions::new();
    opts.remote_callbacks(cb);
    let mut proxy = ProxyOptions::new();
    proxy.auto();
    opts.proxy_options(proxy);
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    remote.push(&[refspec.as_str()], Some(&mut opts)).map_err(|e| {
        Error(format!(
            "O remoto recusou o envio: {}. Se ele andou desde a última busca, puxe primeiro e tente de novo.",
            e.message()
        ))
    })?;
    if !rejected.borrow().is_empty() {
        return err(format!("O remoto recusou o envio: {}. Puxe primeiro e tente de novo.", rejected.borrow().join("; ")));
    }
    // Depois do push, o ramo remoto local acompanha o que acabou de subir.
    let _ = fetch_repo(&repo, cred);
    set_upstream(&repo, &branch)?;
    state(root)
}

/// Desconecta do remoto. Os arquivos e o histórico local ficam.
pub fn disconnect(root: &Path) -> Result<serde_json::Value> {
    let repo = open(root).ok_or_else(|| Error("Este projeto ainda não tem git.".into()))?;
    if repo.find_remote("origin").is_ok() {
        repo.remote_delete("origin")?;
    }
    state(root)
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
    fn file_url(path: &Path) -> String {
        let path = path.display().to_string().replace('\\', "/");
        if path.starts_with('/') { format!("file://{path}") } else { format!("file:///{path}") }
    }

    fn bare_com_um_commit() -> (tempfile::TempDir, std::path::PathBuf, String) {
        let t = tempfile::tempdir().unwrap();
        let bare = t.path().join("remoto.git");
        let repo = Repository::init_bare(&bare).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        drop(repo);
        let seed = t.path().join("seed");
        std::fs::create_dir_all(&seed).unwrap();
        files::write_bytes(&seed, "a.txt", b"um\n").unwrap();
        ensure(&seed).unwrap();
        let cred = Credential::default();
        connect(&seed, &file_url(&bare), "main", &cred).unwrap();
        push(&seed, &cred).unwrap();
        (t, bare, seed.to_string_lossy().to_string())
    }

    #[test]
    fn clona_envia_e_puxa_avanco_direto() { 
        let (t, bare, _seed) = bare_com_um_commit();
        let cred = Credential::default();
        let um = t.path().join("um");
        let dois = t.path().join("dois");
        clone(&file_url(&bare), &um, "", &cred).unwrap();
        clone(&file_url(&bare), &dois, "", &cred).unwrap();
        assert_eq!(std::fs::read_to_string(um.join("a.txt")).unwrap(), "um\n");

        files::write_bytes(&um, "a.txt", b"dois\n").unwrap();
        commit(&um, None, "Troca para dois", "").unwrap();
        let s = push(&um, &cred).unwrap();
        assert_eq!(s["remote"]["ahead"], 0);
        assert_eq!(s["remote"]["behind"], 0);

        let s = fetch(&dois, &cred).unwrap();
        assert_eq!(s["remote"]["behind"], 1);
        let s = pull(&dois, &cred).unwrap();
        assert_eq!(s["remote"]["behind"], 0);
        assert_eq!(std::fs::read_to_string(dois.join("a.txt")).unwrap(), "dois\n");
    }

    #[test]
    fn junta_lados_que_andaram_e_recusa_conflito_e_sujeira() { 
        let (t, bare, _seed) = bare_com_um_commit();
        let cred = Credential::default();
        let um = t.path().join("um");
        let dois = t.path().join("dois");
        clone(&file_url(&bare), &um, "", &cred).unwrap();
        clone(&file_url(&bare), &dois, "", &cred).unwrap();

        // Lados diferentes, arquivos diferentes: merge limpo.
        files::write_bytes(&um, "b.txt", b"do um\n").unwrap();
        commit(&um, None, "Arquivo do um", "").unwrap();
        push(&um, &cred).unwrap();
        files::write_bytes(&dois, "c.txt", b"do dois\n").unwrap();
        commit(&dois, None, "Arquivo do dois", "").unwrap();
        pull(&dois, &cred).unwrap();
        assert!(dois.join("b.txt").exists() && dois.join("c.txt").exists());
        push(&dois, &cred).unwrap();
        pull(&um, &cred).unwrap();

        // Mesmo arquivo, mesmo lugar: conflito nomeado e nada gravado.
        files::write_bytes(&um, "a.txt", b"versao do um\n").unwrap();
        commit(&um, None, "Mexe no a", "").unwrap();
        push(&um, &cred).unwrap();
        files::write_bytes(&dois, "a.txt", b"versao do dois\n").unwrap();
        commit(&dois, None, "Mexe no a tambem", "").unwrap();
        let erro = pull(&dois, &cred).unwrap_err().0;
        assert!(erro.contains("a.txt"), "{erro}");
        assert_eq!(std::fs::read_to_string(dois.join("a.txt")).unwrap(), "versao do dois\n");

        // Mudança sem commit barra o pull antes de qualquer checkout.
        files::write_bytes(&dois, "solto.txt", b"sem commit\n").unwrap();
        let erro = pull(&dois, &cred).unwrap_err().0;
        assert!(erro.contains("sem commit"), "{erro}");
    }

    /// O que derrubava o app ao importar no Android: as raízes entram uma a uma, e lixo é recusado sem cair.
    #[cfg(target_os = "linux")]
    #[test]
    fn raizes_de_seguranca_entram_sem_derrubar_o_app() {
        setup();
        let all = webpki_root_certs::TLS_SERVER_ROOT_CERTS;
        assert_eq!(trust(all.iter().map(|c| c.as_ref())), all.len());
        assert_eq!(trust([&b"lixo"[..], &[]].into_iter()), 0);
        let t = tempfile::tempdir().unwrap();
        // A conexão segura começa com a loja já cheia; sem ninguém do outro lado, volta erro comum.
        assert!(clone("https://127.0.0.1:9/x.git", &t.path().join("x"), "", &Credential::default()).is_err());
    }

    /// `LUMNA_CA=<raiz em DER>`, com as raízes do sistema desligadas: importa de verdade só com o que `trust` pôs.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "usa a internet"]
    fn importa_do_github() {
        setup();
        let t = tempfile::tempdir().unwrap();
        assert_eq!(trust([&std::fs::read(std::env::var("LUMNA_CA").unwrap()).unwrap()[..]].into_iter()), 1);
        clone("https://github.com/dekilled/Emma.git", &t.path().join("com"), "", &Credential::default()).unwrap();
        assert!(t.path().join("com/crates/core/Cargo.toml").exists());
        println!("{} versões", state(&t.path().join("com")).unwrap()["commits"].as_array().unwrap().len());
    }

    #[test]
    fn token_dentro_do_endereco_e_recusado() {
        let t = tempfile::tempdir().unwrap();
        let erro = connect(t.path(), "https://usuario:segredo@github.com/voce/projeto.git", "", &Credential::default()).unwrap_err().0;
        assert!(erro.contains("campo próprio"), "{erro}");
        assert_eq!(validate_url(" github.com/voce/projeto/ ").unwrap(), "https://github.com/voce/projeto");
    }
}
