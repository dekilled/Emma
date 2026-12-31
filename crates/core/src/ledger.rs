//! Ledger de evidências da tarefa.
//!
//! O gate antigo já sabia se alguma ferramenta tinha gravado algo. Este módulo aperta a
//! conferência: uma afirmação específica precisa de um recibo específico e, para arquivo,
//! do arquivo ainda presente no disco. Atualizar a memória não prova que um capítulo foi
//! escrito; gravar um arquivo não prova que os outros dois também foram.

use crate::gate;
use crate::model::Action;
use crate::{files, plugins, tools};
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
}

/// Foto leve da pasta no começo da tarefa. Serve para saber o que mudou durante ela sem
/// depender do relato do modelo.
pub fn snapshot(root: &Path) -> Snapshot {
    let mut out = BTreeMap::new();
    let Ok(list) = files::list(root) else {
        return Snapshot { files: out };
    };

    for file in list {
        let fingerprint = if file.size <= MAX_FINGERPRINT_BYTES {
            std::fs::read(root.join(&file.path)).map(|bytes| fingerprint(&bytes)).unwrap_or(0)
        } else {
            0
        };
        out.insert(tools::norm(&file.path), FileState { size: file.size, fingerprint });
    }

    Snapshot { files: out }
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

/// A resposta conta que algo ainda não funciona?
fn admits_failure(reply: &str) -> bool {
    let low = reply.to_lowercase();
    ["erro", "não funciona", "não está funcionando", "não funcionou", "falh", "problema", "pendente", "defeito", "não consegui"].iter().any(|w| low.contains(w))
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
            && ["não", "nao", "falta", "faltou", "pendente", "não consegui", "nao consegui"]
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

/// Afirmações da resposta que o registro e o disco não sustentam.
#[allow(clippy::too_many_arguments)]
pub fn unverified_claims(
    root: &Path,
    plugins_root: &Path,
    request: &str,
    reply: &str,
    actions: &[Action],
    before: &Snapshot,
    front: bool,
    past_writes: bool,
) -> Vec<String> {
    let after = snapshot(root);
    let changed = changed_paths(before, &after);
    let ok: Vec<&Action> = actions.iter().filter(|a| a.ok).collect();

    let write_targets: BTreeSet<String> = ok
        .iter()
        .filter(|a| tools::is_write(&a.tool))
        .map(|a| tools::norm(&a.target))
        .collect();

    // Recibo de gravação + arquivo presente e não vazio. A mudança desde a foto inicial é
    // evidência extra, mas não é exigida numa retomada, quando a gravação foi antes da foto.
    let verified_writes: BTreeSet<String> = write_targets
        .iter()
        .filter(|path| after.files.get(*path).is_some_and(|state| state.size > 0))
        .cloned()
        .collect();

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
        } else if !admits_failure(reply) {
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
        let old_but_present = front && past_writes && old_path_is_present(&path, &after);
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

    let read_ok = ok.iter().any(|a| {
        matches!(
            a.tool.as_str(),
            "read_file" | "read_records" | "search_memory" | "look_workspace" | "list_files" | "plugin_read" | "plugin_list"
        )
    });
    if says(reply, READ_CLAIMS) && !read_ok {
        push_issue(
            &mut issues,
            "ela afirmou ter lido ou revisado, mas nenhuma leitura consta nesta tarefa".into(),
        );
    }

    let memory_ok = ok.iter().any(|a| matches!(a.tool.as_str(), "update_memory" | "remember"));
    if says(reply, MEMORY_CLAIMS) && !memory_ok {
        push_issue(
            &mut issues,
            "ela afirmou ter atualizado a memória, mas nenhuma atualização de memória consta nesta tarefa".into(),
        );
    }

    let records_ok = ok.iter().any(|a| a.tool == "save_records");
    if says(reply, RECORD_CLAIMS) && !records_ok {
        push_issue(
            &mut issues,
            "ela afirmou ter gravado fichas, mas nenhuma gravação de fichas consta nesta tarefa".into(),
        );
    }

    // O núcleo não tem ferramenta de terminal/teste para a Emma. Sem recibo, não há teste feito.
    if says(reply, TEST_CLAIMS) && !tested {
        push_issue(
            &mut issues,
            "ela afirmou ter testado ou compilado, mas o app não executou teste nem compilação nesta tarefa".into(),
        );
    }

    let commit_ok = ok.iter().any(|a| a.tool == "commit");
    if says(reply, COMMIT_CLAIMS) && !commit_ok {
        push_issue(
            &mut issues,
            "ela afirmou que já houve commit, mas nenhum commit consta nesta tarefa".into(),
        );
    }

    // A foto inicial entra no cálculo para o relatório de mudança não depender só do recibo:
    // se nada mudou e também não há recibo, as regras acima já barram a afirmação.
    let _ = changed;

    issues
}

pub fn nudge(issues: &[String]) -> String {
    format!(
        "[Conferência do app] Sua resposta afirma algo que o registro e o disco não confirmam: {}. Faça agora o que falta com as ferramentas, sem repetir a afirmação. Se um trabalho já começou, corrija só a fala e não abra outro. Se alguma parte não der para fazer, termine dizendo exatamente o que ficou pendente e por quê. A resposta anterior não será mostrada.",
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
        unverified_claims(root, &root.join("plugins"), request, reply, actions, before, false, false)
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
