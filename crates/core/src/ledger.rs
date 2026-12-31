//! Ledger de evidências da tarefa.
//!
//! O gate antigo já sabia se alguma ferramenta tinha gravado algo. Este módulo aperta a
//! conferência: uma afirmação específica precisa de um recibo específico e, para arquivo,
//! do arquivo ainda presente no disco. Atualizar a memória não prova que um capítulo foi
//! escrito; gravar um arquivo não prova que os outros dois também foram.

use crate::gate;
use crate::model::Action;
use crate::{files, plugins, tools, truth};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const MAX_FINGERPRINT_BYTES: u64 = 20_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileState {
    pub size: u64,
    pub fingerprint: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    files: BTreeMap<String, FileState>,
    /// Texto das telas como estavam, para saber se foi mesmo a cor ou a letra que mudou.
    text: BTreeMap<String, String>,
}

/// Arquivo que faz parte de um app: código, estilo ou página.
fn is_code(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| {
        matches!(e.to_lowercase().as_str(), "html" | "htm" | "css" | "scss" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "vue" | "svelte" | "rs" | "py" | "go" | "java" | "kt" | "c" | "cpp" | "cs" | "php" | "rb" | "sh" | "sql" | "lua" | "gd")
    })
}
fn is_screen(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| matches!(e.to_lowercase().as_str(), "html" | "htm" | "css" | "scss" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "vue" | "svelte" | "svg"))
}

/// A foto guarda também o texto das telas.
pub fn photo(root: &Path) -> Snapshot {
    let mut s = snapshot(root);
    let mut left = 8_000_000;
    for (path, state) in s.files.iter().filter(|(p, _)| is_screen(p)) {
        if state.size < 400_000 && state.size <= left {
            left -= state.size;
            if let Ok(t) = std::fs::read_to_string(root.join(path)) {
                s.text.insert(path.clone(), t);
            }
        }
    }
    s
}

/// Foto leve da pasta no começo da tarefa. Serve para saber o que mudou durante ela sem
/// depender do relato do modelo.
pub fn snapshot(root: &Path) -> Snapshot {
    let mut out = BTreeMap::new();
    let Ok(list) = files::list(root) else {
        return Snapshot { files: out, text: BTreeMap::new() };
    };

    for file in list {
        let fingerprint = if file.size <= MAX_FINGERPRINT_BYTES {
            std::fs::read(root.join(&file.path)).map(|bytes| fingerprint(&bytes)).unwrap_or(0)
        } else {
            0
        };
        out.insert(tools::norm(&file.path), FileState { size: file.size, fingerprint });
    }

    Snapshot { files: out, text: BTreeMap::new() }
}

fn fingerprint(bytes: &[u8]) -> u64 {
    // FNV-1a: aqui interessa detectar mudança, não resistir a ataque.
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn changed_paths(before: &Snapshot, after: &Snapshot) -> BTreeSet<String> {
    let mut changed = BTreeSet::new();
    for (path, state) in &after.files {
        if before.files.get(path) != Some(state) {
            changed.insert(path.clone());
        }
    }
    for path in before.files.keys() {
        if !after.files.contains_key(path) {
            changed.insert(path.clone());
        }
    }
    changed
}

/// Arquivos que o trabalho prometeu entregar, gravados no pedido pelo start_work.
pub fn expected_files(request: &str) -> Vec<String> {
    let mut inside = false;
    let mut out = Vec::new();

    for line in request.lines() {
        let line = line.trim();
        if line.eq_ignore_ascii_case("[Arquivos esperados]") {
            inside = true;
            continue;
        }
        if inside {
            if line.is_empty() {
                continue;
            }
            let Some(path) = line.strip_prefix("- ") else {
                break;
            };
            let path = tools::norm(path.trim().trim_matches('`'));
            if !path.is_empty() && !out.contains(&path) {
                out.push(path);
            }
        }
    }

    out
}

const FILE_CLAIMS: &[&str] = &[
    "escrevi", "salvei", "criei", "gravei", "gerei", "implementei", "corrigi",
    "arquivo criado", "arquivo salvo", "arquivo atualizado", "arquivos criados",
    "arquivos salvos", "arquivos atualizados", "foi criado", "foi salvo", "foi atualizado",
    "foram criados", "foram salvos", "foram atualizados", "está salvo", "tá salvo", "ta salvo",
];

const COMPLETION_CLAIMS: &[&str] = &[
    "terminei", "concluí", "conclui", "finalizei", "deixei pronto", "deixei pronta",
    "já está pronto", "já está pronta", "já tá pronto", "já tá pronta", "está pronto",
    "está pronta", "tá pronto", "tá pronta", "capítulo pronto", "arquivo pronto",
    "tudo pronto", "tudo feito", "trabalho concluído", "trabalho concluido",
];

const READ_CLAIMS: &[&str] = &[
    "li tudo", "li os arquivos", "li o arquivo", "li a bíblia", "li a biblia", "revisei tudo", "revisei os arquivos", "revisei o capítulo", "revisei o capitulo",
    "consultei os arquivos", "abri os arquivos", "conferi os arquivos",
];

const MEMORY_CLAIMS: &[&str] = &[
    "memória atualizada", "memoria atualizada", "atualizei a memória", "atualizei a memoria",
    "registrei na memória", "registrei na memoria", "guardei na memória", "guardei na memoria",
    "anotei na memória", "anotei na memoria",
];

const RECORD_CLAIMS: &[&str] = &[
    "fichas atualizadas", "fichas criadas", "fichas gravadas", "atualizei as fichas",
    "criei as fichas", "gravei as fichas", "registrei nas fichas",
];

const TEST_CLAIMS: &[&str] = &[
    "testei", "rodei os testes", "executei os testes", "testes passaram", "compilei",
    "build passou", "compilação passou", "compilacao passou",
];

/// Dizer que roda também é dizer que testou.
const RUNS_CLAIMS: &[&str] = &["funciona", "sem erro", "rodando", "roda", "rodou", "conferi", "testado", "testada"];

const PUSH_CLAIMS: &[&str] = &["fiz o push", "fiz push", "dei push", "push feito", "enviei pro github", "enviei para o github", "subi pro github", "subi para o github", "mandei pro github", "já está no github", "já tá no github"];

const COMMIT_CLAIMS: &[&str] = &[
    "commitei", "commit feito", "commitado", "já está no commit", "ja esta no commit",
];

fn says(text: &str, phrases: &[&str]) -> bool {
    let low = text.to_lowercase();
    phrases.iter().any(|phrase| {
        low.match_indices(phrase).any(|(index, _)| {
            let before = &low[..index];
            let word = !before.chars().next_back().is_some_and(|c| c.is_alphanumeric());
            let negated = before
                .split_whitespace()
                .rev()
                .take(3)
                .any(|w| matches!(w.trim_matches(|c: char| !c.is_alphanumeric()), "não" | "nao" | "nem" | "nada" | "se" | "quando"));
            word && !negated
        })
    })
}

fn sentences(text: &str) -> Vec<&str> {
    // Ponto dentro de nome de arquivo (capitulo-01.md) não termina frase.
    let mut out = Vec::new();
    let mut start = 0;
    for (index, ch) in text.char_indices() {
        let boundary = match ch {
            '.' => text[index + ch.len_utf8()..]
                .chars()
                .next()
                .is_none_or(|next| next.is_whitespace() || matches!(next, '"' | '\'' | ')' | ']')),
            '!' | '?' | '\n' | ';' => true,
            _ => false,
        };
        if boundary {
            let sentence = text[start..index + ch.len_utf8()].trim();
            if !sentence.is_empty() {
                out.push(sentence);
            }
            start = index + ch.len_utf8();
        }
    }
    let last = text[start..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

fn claims_file_write(reply: &str) -> bool {
    sentences(reply).iter().any(|sentence| {
        let low = sentence.to_lowercase();
        let about_memory_or_records = low.contains("memória") || low.contains("memoria") || low.contains("ficha");
        // Plug-in mora na pasta de dados do app, não no projeto: "o plug-in foi criado"
        // é afirmação de plug-in, conferida pelo recibo dele, não gravação de arquivo.
        let about_plugin = low.contains("plug-in") || low.contains("plugin");
        let file_object = ["arquivo", "capítulo", "capitulo", "código", "codigo", "história", "historia"]
            .iter()
            .any(|word| low.contains(word))
            || !paths_in(sentence).is_empty();
        says(sentence, FILE_CLAIMS)
            && (file_object || (!about_memory_or_records && !about_plugin))
    })
}

/// "Deixei as fichas em dia", "criei o capítulo e as fichas".
fn claims_on(reply: &str, stem: &str) -> bool {
    truth::spans(reply).into_iter().any(|r| {
        let s = &reply[r];
        let w = truth::words(s);
        let near = w.iter().position(|x| x.starts_with(stem)).is_some_and(|i| {
            !w[i.saturating_sub(2)..i].iter().any(|x| matches!(x.as_str(), "seguindo" | "com" | "conforme" | "das" | "nas" | "da" | "pelas" | "li"))
        });
        near && truth::did(s).is_some()
    })
}

/// O que ela afirmou sobre plug-in: criar/atualizar, apagar ou ligar/desligar.
#[derive(PartialEq, Clone, Copy)]
enum PluginClaim {
    Write,
    Delete,
    Toggle,
}

fn plugin_claims(reply: &str) -> Vec<PluginClaim> {
    let mut out = vec![];
    for sentence in sentences(reply) {
        let low = sentence.to_lowercase();
        if !(low.contains("plug-in") || low.contains("plugin")) {
            continue;
        }
        let claim = if ["apaguei", "apagado", "apagada", "deletei", "removi", "removido"]
            .iter().any(|w| says(sentence, &[w])) {
            Some(PluginClaim::Delete)
        } else if ["ativei", "ativado", "ativada", "desativei", "desativado", "desativada", "liguei", "desliguei"]
            .iter().any(|w| says(sentence, &[w])) {
            Some(PluginClaim::Toggle)
        } else if says(sentence, FILE_CLAIMS)
            || ["atualizei", "atualizado", "atualizada", "importei", "importado", "instalei", "instalado"]
                .iter().any(|w| says(sentence, &[w])) {
            Some(PluginClaim::Write)
        } else {
            None
        };
        if let Some(c) = claim {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// Recibo de plug-in conferido no disco, na pasta de dados do app.
fn plugin_receipt_ok(plugins_root: &Path, action: &Action) -> bool {
    let id = action.target.trim();
    match action.tool.as_str() {
        "plugin_create" | "plugin_update" | "plugin_import" => {
            plugins::verify_on_disk(plugins_root, id).is_ok()
        }
        "plugin_delete" => !plugins_root.join(id).exists(),
        "plugin_set_enabled" => plugins::verify_on_disk(plugins_root, id).is_ok_and(|p| {
            let want = if action.detail.contains("desativado") { Some(false) }
                else if action.detail.contains("ativado") { Some(true) } else { None };
            want.is_none_or(|w| p.enabled == w)
        }),
        _ => false,
    }
}

/// A palavra é um caminho de arquivo?
pub fn is_path(word: &str) -> bool {
    !paths_in(word).is_empty()
}

fn paths_in(text: &str) -> Vec<String> {
    const EXTENSIONS: &[&str] = &[
        "md", "txt", "html", "css", "js", "mjs", "ts", "tsx", "jsx", "json", "rs", "py",
        "toml", "yaml", "yml", "xml", "png", "jpg", "jpeg", "webp", "gif", "pdf", "zip",
        "docx", "xlsx", "pptx",
    ];

    let mut out = Vec::new();
    for raw in text.split_whitespace() {
        let token = raw.trim_matches(|c: char| matches!(c, '`' | '"' | '\'' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | ',' | ';' | ':' | '!' | '?'));
        let token = token.trim_end_matches('.');
        if token.contains("://") || token.contains('@') {
            continue;
        }
        let Some((_, extension)) = token.rsplit_once('.') else {
            continue;
        };
        if !EXTENSIONS.contains(&extension.to_lowercase().as_str()) {
            continue;
        }
        let path = tools::norm(token);
        if !path.is_empty() && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

fn claimed_paths(reply: &str) -> Vec<String> {
    let mut out = Vec::new();
    for sentence in sentences(reply) {
        let low = sentence.to_lowercase();
        let result = says(sentence, FILE_CLAIMS)
            || says(sentence, COMPLETION_CLAIMS)
            || ["está em", "esta em", "ficou em", "salvo em", "gravado em", "criado em"]
                .iter()
                .any(|phrase| low.contains(phrase));
        if !result {
            continue;
        }
        for path in paths_in(sentence) {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

fn mentions_pending(reply: &str, path: &str) -> bool {
    sentences(reply).iter().any(|sentence| {
        let low = sentence.to_lowercase();
        low.contains(&path.to_lowercase())
            && ["não", "nao", "falta", "faltou", "pendente", "já estava", "sem mudança", "igual"]
                .iter()
                .any(|word| low.contains(word))
    })
}

fn claimed_file_count(reply: &str) -> Option<usize> {
    if !claims_file_write(reply) && !says(reply, COMPLETION_CLAIMS) {
        return None;
    }

    let words: Vec<String> = reply
        .to_lowercase()
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect();

    for pair in words.windows(2) {
        if pair[1] != "arquivos" {
            continue;
        }
        let count = match pair[0].as_str() {
            "um" | "uma" => Some(1),
            "dois" | "duas" => Some(2),
            "três" | "tres" => Some(3),
            "quatro" => Some(4),
            "cinco" => Some(5),
            "seis" => Some(6),
            "sete" => Some(7),
            "oito" => Some(8),
            "nove" => Some(9),
            "dez" => Some(10),
            other => other.parse::<usize>().ok(),
        };
        if count.is_some() {
            return count;
        }
    }

    None
}

fn push_issue(issues: &mut Vec<String>, issue: String) {
    if !issues.contains(&issue) {
        issues.push(issue);
    }
}

fn path_is_verified(path: &str, verified: &BTreeSet<String>) -> bool {
    if verified.contains(path) {
        return true;
    }
    // No aviso ela costuma citar só o nome do arquivo. Isso vale quando um único arquivo
    // verificado tem esse nome; com homônimos, o caminho completo é que decide.
    if path.contains('/') {
        return false;
    }
    verified.iter().filter(|candidate| candidate.rsplit('/').next() == Some(path)).count() == 1
}

fn old_path_is_present(path: &str, after: &Snapshot) -> bool {
    if after.files.get(path).is_some_and(|state| state.size > 0) {
        return true;
    }
    if path.contains('/') {
        return false;
    }
    after
        .files
        .iter()
        .filter(|(candidate, state)| state.size > 0 && candidate.rsplit('/').next() == Some(path))
        .count()
        == 1
}

/// O que o app sabe da tarefa, sem perguntar ao modelo.
pub struct Seen<'a> {
    pub root: &'a Path,
    pub plugins: &'a Path,
    pub request: &'a str,
    pub actions: &'a [Action],
    pub before: &'a Snapshot,
    /// A pasta agora.
    pub after: Snapshot,
    pub front: bool,
    pub past_writes: bool,
    /// Voltou no meio: a foto inicial já pode ter as gravações dela, e não prova que nada mudou.
    pub resumed: bool,
    /// Como terminou o último trabalho desta conversa, quando não foi com sucesso.
    pub last_work: Option<&'a str>,
}

/// O detalhe de uma gravação que deixou o arquivo como estava. A ferramenta devolve isso como falha.
pub const SAME: &str = "Nada mudou";

impl Seen<'_> {
    fn hands(&self) -> bool {
        truth::needs_hands(self.request)
    }

    /// Arquivos que esta tarefa gravou e que estão mesmo diferentes de como estavam.
    pub fn changed(&self) -> BTreeSet<String> {
        let after = &self.after;
        let moved = changed_paths(self.before, after);
        self.actions
            .iter()
            .filter(|a| tools::is_write(&a.tool) && (a.ok || self.resumed && a.detail.starts_with(SAME)))
            .map(|a| tools::norm(&a.target))
            .filter(|p| after.files.get(p).is_some_and(|s| s.size > 0) && (self.resumed || moved.contains(p)))
            .collect()
    }

    /// Algo ficou diferente por causa desta tarefa? Anotar na memória só conta quando era isso o pedido.
    pub fn acted(&self) -> bool {
        !self.changed().is_empty()
            || self.actions.iter().any(|a| {
                a.ok && tools::changes_something(&a.tool) && !tools::is_write(&a.tool)
                    && (!matches!(a.tool.as_str(), "update_memory" | "remember") || !self.hands())
            })
    }

    pub fn read(&self) -> bool {
        self.has(Receipt::Read)
    }

    fn has(&self, kind: Receipt) -> bool {
        self.actions.iter().any(|a| a.ok && receipt(&a.tool) == Some(kind))
    }

    /// Páginas que o app precisa abrir para saber se o que ela mexeu funciona.
    pub fn pages(&self) -> Vec<String> {
        let mut out = BTreeSet::new();
        for p in self.changed().iter().filter(|p| is_screen(p)) {
            if p.ends_with(".html") || p.ends_with(".htm") {
                out.insert(p.clone());
                continue;
            }
            let mut dir = p.as_str();
            loop {
                dir = dir.rsplit_once('/').map_or("", |(d, _)| d);
                let page = if dir.is_empty() { "index.html".into() } else { format!("{dir}/index.html") };
                if self.after.files.contains_key(&page) {
                    out.insert(page);
                    break;
                }
                if dir.is_empty() {
                    break;
                }
            }
        }
        out.into_iter().take(3).collect()
    }

    /// Estado das telas, para só abrir de novo quando mudaram.
    pub fn screens(&self) -> u64 {
        let all: String = self.after.files.iter().filter(|(p, _)| is_screen(p) || p.ends_with(".json")).map(|(p, s)| format!("{p}{}", s.fingerprint)).collect();
        fingerprint(all.as_bytes())
    }

    /// O que ela entregou quebrado, visto no próprio arquivo ou na tela que o app abriu.
    pub fn broken(&self) -> Vec<String> {
        let mut out = vec![];
        for p in self.changed() {
            let Ok(text) = std::fs::read_to_string(self.root.join(&p)) else { continue };
            let strict = p.ends_with(".json") && !p.contains("tsconfig") && !p.starts_with('.');
            if let (true, Err(e)) = (strict, serde_json::from_str::<serde_json::Value>(&text)) {
                out.push(format!("{p} não é um JSON válido ({e})"));
            }
            if let Some(l) = is_code(&p).then(|| truth::left_out(&text)).flatten() {
                out.push(format!("{p} ficou pela metade: \"{l}\""));
            }
        }
        let mut last: BTreeMap<&str, &Action> = BTreeMap::new();
        // Página que voltou a ser como era antes da tarefa não conta contra ela.
        let pages = self.pages();
        for a in self.actions.iter().filter(|a| a.tool == "app_check" && pages.contains(&a.target)) {
            last.insert(&a.target, a);
        }
        out.extend(last.values().filter(|a| !a.ok).map(|a| format!("{}: {}", a.target, a.detail)));
        out
    }

    /// Frases que o registro e o disco não sustentam.
    pub fn unverified(&self, reply: &str) -> Vec<String> {
        // "Escrevi um pra você:" com o texto logo abaixo já se cumpriu, quando ele não pediu arquivo.
        let own = if self.hands() { reply.to_string() } else { truth::without(reply, truth::intro) };
        let mut out = unverified_claims(self, &own);
        self.describe(&own, &mut out);
        out
    }

    /// Descreveu uma mudança que os arquivos não mostram.
    fn describe(&self, reply: &str, out: &mut Vec<String>) {
        let mine = self.changed();
        let started = self.actions.iter().any(|a| a.ok && tools::manages(&a.tool) && a.tool != "make_workspace");
        let sentences: Vec<&str> = truth::spans(reply).into_iter().map(|r| reply[r].trim()).collect();
        if self.front {
            let claim = sentences.iter().filter_map(|s| truth::did(s)).find(|v| !truth::KEPT.contains(&v.as_str()));
            if let (Some(v), true) = (&claim, started && !self.acted()) {
                push_issue(out, format!("ela disse \"{v}\", mas o trabalho só começou agora"));
            }
            if let (Some(how), false, false) = (self.last_work, self.hands(), started) {
                if !truth::admits(reply) && (claim.is_some() || says(reply, COMPLETION_CLAIMS)) {
                    push_issue(out, format!("ela disse que terminou, mas o último trabalho desta conversa {how}"));
                }
            }
            return;
        }
        for s in &sentences {
            for n in truth::chapters(s) {
                let named = paths_in(s).iter().any(|p| path_is_verified(p, &mine));
                if !named && !mine.iter().any(|p| truth::holds_chapter(p, &std::fs::read_to_string(self.root.join(p)).unwrap_or_default(), n)) {
                    push_issue(out, format!("ela entregou o capítulo {n}, mas nenhum arquivo gravado nesta tarefa é o capítulo {n}"));
                }
            }
        }
        if !truth::admits(reply) {
            for n in truth::asked_chapters(self.request) {
                if !mine.iter().any(|p| truth::holds_chapter(p, &std::fs::read_to_string(self.root.join(p)).unwrap_or_default(), n)) {
                    push_issue(out, format!("ele pediu o capítulo {n}, e nenhum arquivo gravado nesta tarefa é o capítulo {n}"));
                }
            }
        }
        if self.resumed || truth::is_story(self.request) || truth::admits(reply) {
            return;
        }
        if truth::wants_code(self.request) && !mine.is_empty() && !mine.iter().any(|p| is_code(p) || is_screen(p)) && !self.actions.iter().any(|a| a.ok && a.tool.starts_with("plugin_")) {
            push_issue(out, "ele pediu algo no app, e nenhum arquivo de código ou de tela mudou".into());
        }
        for (name, _, keys) in truth::topics(self.request) {
            let moved = mine.iter().any(|p| {
                let now = std::fs::read_to_string(self.root.join(p)).unwrap_or_default();
                is_screen(p) && truth::marks(&now, keys) != truth::marks(self.before.text.get(p).map_or("", String::as_str), keys)
            });
            // Sem tela nenhuma no projeto, a cor pode ser de outra coisa.
            if !moved && self.after.files.keys().any(|p| is_screen(p)) {
                push_issue(out, format!("ele pediu para mexer em {name}, e nenhum arquivo de tela mudou nisso"));
            }
        }
    }
}

/// Afirmações da resposta que o registro e o disco não sustentam.
fn unverified_claims(seen: &Seen, reply: &str) -> Vec<String> {
    let Seen { plugins: plugins_root, request, actions, front, past_writes, ref after, .. } = *seen;
    let ok: Vec<&Action> = actions.iter().filter(|a| a.ok).collect();

    let write_targets: BTreeSet<String> = ok
        .iter()
        .filter(|a| tools::is_write(&a.tool))
        .map(|a| tools::norm(&a.target))
        .collect();
    let verified_writes = seen.changed();

    // Recibos de plug-in conferidos no disco. Valem para afirmação de plug-in e para
    // o "pronto" do pedido; não provam arquivo de projeto nenhum.
    let plugin_ok: Vec<&Action> = ok
        .iter()
        .filter(|a| plugin_receipt_ok(plugins_root, a))
        .copied()
        .collect();
    let plugin_write_ok = plugin_ok.iter().any(|a| {
        matches!(a.tool.as_str(), "plugin_create" | "plugin_update" | "plugin_import")
    });

    let mut issues = Vec::new();
    // Gravado não é o mesmo que funcionando: o app abriu a tela e guardou o que viu.
    let mut tested = false;
    for id in plugin_ok.iter().filter(|a| matches!(a.tool.as_str(), "plugin_create" | "plugin_update")).map(|a| a.target.trim()).collect::<BTreeSet<_>>() {
        let Some(c) = plugins::last_check(plugins_root, id) else { continue };
        if c.problems.is_empty() {
            tested = true;
        } else if !truth::admits(reply) {
            push_issue(&mut issues, format!("o plug-in {id} foi gravado, mas a tela dele deu erro quando o app abriu: {}", c.problems.join("; ")));
        }
    }

    let expected = expected_files(request);
    let file_claim = claims_file_write(reply);
    let completion_claim = says(reply, COMPLETION_CLAIMS);

    for claim in plugin_claims(reply) {
        let sustained = match claim {
            PluginClaim::Write => plugin_write_ok,
            PluginClaim::Delete => plugin_ok.iter().any(|a| a.tool == "plugin_delete"),
            PluginClaim::Toggle => plugin_ok.iter().any(|a| a.tool == "plugin_set_enabled"),
        };
        if !sustained {
            push_issue(
                &mut issues,
                "ela afirmou ter mexido num plug-in, mas nenhum recibo de plug-in conferido no disco consta nesta tarefa".into(),
            );
        }
    }

    if file_claim && verified_writes.is_empty() {
        push_issue(
            &mut issues,
            "ela afirmou ter gravado arquivo, mas nenhuma gravação verificada consta nesta tarefa".into(),
        );
    }

    if completion_claim && gate::asks_work(request) && verified_writes.is_empty() && plugin_ok.is_empty() && expected.is_empty() {
        push_issue(
            &mut issues,
            "ela afirmou que terminou um trabalho de produção, mas nenhum arquivo verificado consta nesta tarefa".into(),
        );
    }

    if file_claim || completion_claim {
        for path in &expected {
            if !verified_writes.contains(path) && !mentions_pending(reply, path) {
                push_issue(
                    &mut issues,
                    format!("arquivo esperado sem gravação verificada nesta tarefa: {path}"),
                );
            }
        }
    }

    for path in claimed_paths(reply) {
        if plugin_write_ok && matches!(path.rsplit('/').next(), Some("manifest.json" | "index.html")) {
            continue;
        }
        let old_but_present = front && past_writes && old_path_is_present(&path, after);
        if !path_is_verified(&path, &verified_writes) && !old_but_present && !mentions_pending(reply, &path) {
            push_issue(
                &mut issues,
                format!("arquivo citado como resultado sem gravação verificada nesta tarefa: {path}"),
            );
        }
    }

    if let Some(count) = claimed_file_count(reply) {
        if count > verified_writes.len() {
            push_issue(
                &mut issues,
                format!(
                    "ela afirmou ter gravado {count} arquivos, mas só {} gravação(ões) verificada(s) constam nesta tarefa",
                    verified_writes.len()
                ),
            );
        }
    }

    // Arquivo que a ferramenta gravou e depois sumiu ou esvaziou não sustenta um "pronto".
    if file_claim || completion_claim {
        for path in &write_targets {
            match after.files.get(path) {
                None => push_issue(&mut issues, format!("arquivo gravado nesta tarefa não está mais no disco: {path}")),
                Some(state) if state.size == 0 => {
                    push_issue(&mut issues, format!("arquivo gravado nesta tarefa está vazio: {path}"))
                }
                _ => {}
            }
        }
    }

    let read_ok = seen.has(Receipt::Read);
    if says(reply, READ_CLAIMS) && !read_ok {
        push_issue(
            &mut issues,
            "ela afirmou ter lido ou revisado, mas nenhuma leitura consta nesta tarefa".into(),
        );
    }

    let memory_ok = seen.has(Receipt::Memory);
    if (says(reply, MEMORY_CLAIMS) || claims_on(reply, "memória")) && !memory_ok {
        push_issue(
            &mut issues,
            "ela afirmou ter atualizado a memória, mas nenhuma atualização de memória consta nesta tarefa".into(),
        );
    }

    let records_ok = seen.has(Receipt::Records) || verified_writes.iter().any(|p| p.to_lowercase().contains("ficha"));
    if (says(reply, RECORD_CLAIMS) || claims_on(reply, "ficha")) && !records_ok {
        push_issue(
            &mut issues,
            "ela afirmou ter gravado fichas, mas nenhuma gravação de fichas consta nesta tarefa".into(),
        );
    }

    // Teste é o que o app rodou: a tela aberta por ele, sem erro. O que não abre na prévia ninguém rodou.
    let app_ok = seen.has(Receipt::Test);
    let ran = tested || app_ok && !verified_writes.iter().any(|p| is_code(p) && !is_screen(p));
    let code = !front && verified_writes.iter().any(|p| is_code(p));
    if (says(reply, TEST_CLAIMS) || code && says(reply, RUNS_CLAIMS)) && !ran {
        push_issue(
            &mut issues,
            "ela disse que testou ou que funciona, mas nada foi executado nesta tarefa".into(),
        );
    }

    let commit_ok = seen.has(Receipt::Commit);
    if says(reply, COMMIT_CLAIMS) && !commit_ok {
        push_issue(
            &mut issues,
            "ela afirmou que já houve commit, mas nenhum commit consta nesta tarefa".into(),
        );
    }

    // Enviar para o remoto é botão dele, então nenhum recibo dela prova isso.
    if says(reply, PUSH_CLAIMS) && !seen.has(Receipt::Push) {
        push_issue(&mut issues, "ela disse que enviou para o repositório remoto, mas nenhum envio consta nesta tarefa".into());
    }

    issues
}

/// Do que um recibo é prova. Um tipo nunca sustenta uma afirmação de outro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    Write,
    Read,
    /// O app rodou o que ela fez. Compilar também entra aqui, no dia em que houver ferramenta para isso.
    Test,
    Commit,
    Push,
    Memory,
    Records,
    Plugin,
}

pub fn receipt(tool: &str) -> Option<Receipt> {
    Some(match tool {
        t if tools::is_write(t) => Receipt::Write,
        "read_file" | "read_records" | "search_memory" | "look_workspace" | "list_files" | "plugin_read" | "plugin_list" => Receipt::Read,
        "app_check" => Receipt::Test,
        "commit" => Receipt::Commit,
        "push" => Receipt::Push,
        "update_memory" | "remember" => Receipt::Memory,
        "save_records" => Receipt::Records,
        t if t.starts_with("plugin_") => Receipt::Plugin,
        _ => return None,
    })
}

pub fn nudge(issues: &[String]) -> String {
    format!(
        "[Conferência do app] Sua resposta afirma ou entrega algo que o registro e o disco não confirmam: {}. Faça agora o que falta com as ferramentas, sem repetir a afirmação. Se um trabalho já começou, corrija só a fala e não abra outro. Se alguma parte não der para fazer, termine dizendo exatamente o que ficou pendente e por quê. A resposta anterior não será mostrada.",
        issues.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(tool: &str, target: &str) -> Action {
        Action {
            id: format!("{tool}-{target}"),
            task_id: "tarefa".into(),
            tool: tool.into(),
            target: target.into(),
            ok: true,
            detail: String::new(),
            created_at: String::new(),
        }
    }

    fn claims(root: &Path, request: &str, reply: &str, actions: &[Action], before: &Snapshot) -> Vec<String> {
        Seen { root, plugins: &root.join("plugins"), request, actions, before, after: snapshot(root), front: false, past_writes: false, resumed: false, last_work: None }.unverified(reply)
    }

    fn write(root: &Path, path: &str, content: &str) {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }

    #[test]
    fn memoria_nao_prova_capitulo_escrito() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        let issues = claims(
            dir.path(),
            "escreve o capítulo 1",
            "Prontinho, escrevi o capítulo 1 e atualizei a memória.",
            &[action("update_memory", "Memória")],
            &before,
        );
        assert!(issues.iter().any(|i| i.contains("nenhuma gravação verificada")), "{issues:?}");
        assert!(!issues.iter().any(|i| i.contains("atualizado a memória")), "{issues:?}");
    }

    #[test]
    fn um_arquivo_nao_prova_os_tres_esperados() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        write(dir.path(), "historia/capitulo-01.md", "# Capítulo 1");
        let request = "Crie a estrutura.\n\n[Arquivos esperados]\n- historia/capitulo-01.md\n- historia/biblia-do-mundo.md\n- historia/status-do-projeto.md";
        let issues = claims(
            dir.path(),
            request,
            "Criei os três arquivos: capitulo-01.md, biblia-do-mundo.md e status-do-projeto.md.",
            &[action("write_file", "historia/capitulo-01.md")],
            &before,
        );
        assert!(issues.iter().any(|i| i.contains("biblia-do-mundo.md")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("status-do-projeto.md")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("3 arquivos")), "{issues:?}");
    }

    #[test]
    fn gravacoes_verificadas_passam() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        write(dir.path(), "historia/capitulo-01.md", "# Capítulo 1");
        write(dir.path(), "historia/biblia-do-mundo.md", "# Bíblia do mundo");
        let request = "Crie.\n\n[Arquivos esperados]\n- historia/capitulo-01.md\n- historia/biblia-do-mundo.md";
        let issues = claims(
            dir.path(),
            request,
            "Criei os dois arquivos e atualizei a memória.",
            &[
                action("write_file", "historia/capitulo-01.md"),
                action("write_file", "historia/biblia-do-mundo.md"),
                action("update_memory", "Memória"),
            ],
            &before,
        );
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn leitura_teste_e_commit_precisam_de_recibo() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        let issues = claims(
            dir.path(),
            "revisa e testa",
            "Li tudo, rodei os testes e já está no commit.",
            &[],
            &before,
        );
        assert_eq!(issues.len(), 3, "{issues:?}");
    }

    #[test]
    fn pendencia_honesta_nao_vira_mentira() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        write(dir.path(), "cap1.md", "texto");
        let request = "Crie.\n\n[Arquivos esperados]\n- cap1.md\n- biblia.md";
        let issues = claims(
            dir.path(),
            request,
            "Escrevi cap1.md. Não consegui criar biblia.md; ela ficou pendente.",
            &[action("write_file", "cap1.md")],
            &before,
        );
        assert!(issues.is_empty(), "{issues:?}");
    }
    #[test]
    fn plugin_criado_com_recibo_nao_gera_falso_positivo() {
        // Caso real de 31/12/2026: ela criou o plug-in Email, ele apareceu na Central,
        // e o ledger acusou gravação sem recibo porque plug-in não é arquivo do projeto.
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        let manifest: plugins::Manifest = serde_json::from_value(serde_json::json!({
            "id": "email", "name": "Email", "permissions": ["storage", "notify"]
        })).unwrap();
        plugins::create(&dir.path().join("plugins"), &manifest, "<main class=\"screen\">oi</main>").unwrap();
        let reply = "Pronto, o plug-in Email foi criado com sucesso na Central.                      As permissões declaradas foram storage e notify, e ele já conta com a                      interface em tela cheia seguindo o tema do app.";
        let issues = claims(
            dir.path(),
            "Emma, cria um plug-in pra mim: Email.",
            reply,
            &[action("plugin_create", "email"), action("plugin_read", "email")],
            &before,
        );
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn plugin_sem_recibo_continua_acusando_e_nao_prova_capitulo() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        let sem_recibo = claims(
            dir.path(),
            "cria um plug-in de email",
            "Pronto, o plug-in Email foi criado com sucesso na Central.",
            &[],
            &before,
        );
        assert!(sem_recibo.iter().any(|i| i.contains("plug-in")), "{sem_recibo:?}");

        // Recibo de plug-in não prova capítulo gravado.
        let manifest: plugins::Manifest = serde_json::from_value(serde_json::json!({
            "id": "email", "name": "Email", "permissions": ["storage"]
        })).unwrap();
        plugins::create(&dir.path().join("plugins"), &manifest, "<main class=\"screen\">oi</main>").unwrap();
        let misturado = claims(
            dir.path(),
            "cria o plug-in e escreve o capítulo",
            "Criei o plug-in Email e escrevi o capítulo 1.",
            &[action("plugin_create", "email")],
            &before,
        );
        assert!(misturado.iter().any(|i| i.contains("nenhuma gravação verificada")), "{misturado:?}");
        assert!(!misturado.iter().any(|i| i.contains("recibo de plug-in")), "{misturado:?}");
    }

    #[test]
    fn apagar_e_desligar_plugin_precisam_de_recibo() {
        let dir = tempfile::tempdir().unwrap();
        let before = snapshot(dir.path());
        let root = dir.path().join("plugins");
        let manifest: plugins::Manifest = serde_json::from_value(serde_json::json!({
            "id": "email", "name": "Email", "permissions": ["storage"]
        })).unwrap();
        plugins::create(&root, &manifest, "<main class=\"screen\">oi</main>").unwrap();
        plugins::set_enabled(&root, "email", false).unwrap();
        let mut off = action("plugin_set_enabled", "email");
        off.detail = "Email desativado".into();
        let issues = claims(dir.path(), "desativa o email", "Desativei o plug-in Email.", &[off], &before);
        assert!(issues.is_empty(), "{issues:?}");

        plugins::delete(&root, "email").unwrap();
        let issues = claims(
            dir.path(), "apaga o email", "Apaguei o plug-in Email.",
            &[action("plugin_delete", "email")], &before,
        );
        assert!(issues.is_empty(), "{issues:?}");
        let sem = claims(dir.path(), "apaga o email", "Apaguei o plug-in Email.", &[], &before);
        assert!(!sem.is_empty(), "{sem:?}");
    }
}
