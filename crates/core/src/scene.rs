//! Encontra diálogo corrido em texto de história: fala atrás de fala, sem cena em volta.

use crate::files;
use crate::model::Msg;
use std::path::Path;

/// Falas quase sem narração, seguidas, a partir das quais o trecho é corrido.
const BARE: usize = 4;
/// Narração que já conta como cena, dentro da fala e em parágrafo próprio.
const BEAT: usize = 8;
const PARAGRAPH: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Rush {
    pub path: String,
    /// As falas nuas do trecho, na ordem.
    pub lines: Vec<String>,
}

fn words(s: &str) -> usize {
    s.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

/// Palavras de narração na linha, se ela for uma fala.
fn narration(line: &str) -> Option<usize> {
    if let Some(rest) = line.strip_prefix(['—', '–']) {
        let rest = rest.replace('–', "—");
        // Fala, narração, fala, narração...
        return Some(rest.split('—').skip(1).step_by(2).map(words).sum());
    }
    if line.starts_with(['“', '"', '«']) {
        let (mut inside, mut out) = (false, String::new());
        for c in line.chars() {
            match c {
                '“' | '«' => inside = true,
                '”' | '»' => inside = false,
                '"' => inside = !inside,
                c if !inside => out.push(c),
                _ => {}
            }
        }
        return Some(words(&out));
    }
    None
}

/// Cada trecho corrido do texto, com as falas nuas dele.
pub fn rushed(text: &str) -> Vec<Vec<String>> {
    let (mut found, mut run, mut code) = (vec![], vec![], false);
    let mut close = |run: &mut Vec<String>| {
        let r = std::mem::take(run);
        if r.len() >= BARE {
            found.push(r);
        }
    };
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.starts_with("```") {
            code = !code;
            close(&mut run);
            continue;
        }
        let cut = line.starts_with(['#', '|', '>']) || line.chars().all(|c| "-*_ ".contains(c));
        if code || cut {
            close(&mut run);
            continue;
        }
        match narration(line) {
            Some(n) if n < BEAT => run.push(line.to_string()),
            None if words(line) < PARAGRAPH => {}
            _ => close(&mut run),
        }
    }
    close(&mut run);
    found
}

/// Ele pediu para desenvolver o que está corrido: vale o arquivo inteiro, não só o que ela escreveu agora.
fn about_scenes(request: &str) -> bool {
    let r = request.to_lowercase();
    r.contains("fala atrás de fala") || r.split(|c: char| !c.is_alphanumeric()).any(|w| ["corrid", "apressad", "rush", "desenvolv"].iter().any(|s| w.starts_with(s)))
}

/// O que ficou corrido nos arquivos de texto que ela gravou neste trabalho.
pub fn pending(root: &Path, request: &str, msgs: &[Msg]) -> Vec<Rush> {
    let (mut paths, mut wrote): (Vec<String>, String) = Default::default();
    for call in msgs.iter().flat_map(|m| if let Msg::Assistant { calls, .. } = m { calls.as_slice() } else { &[] }) {
        let field = match call.name.as_str() {
            "write_file" => "content",
            "edit_file" => "new_text",
            _ => continue,
        };
        let (Some(path), Some(text)) = (call.input["path"].as_str(), call.input[field].as_str()) else { continue };
        let path = crate::tools::norm(path);
        let low = path.to_lowercase();
        if ![".md", ".markdown", ".txt"].iter().any(|e| low.ends_with(e)) {
            continue;
        }
        wrote.push_str(text);
        wrote.push('\n');
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let all = about_scenes(request);
    let mut out = vec![];
    for path in paths {
        let Ok(text) = files::read_text(root, &path) else { continue };
        for lines in rushed(&text) {
            // Trecho antigo, que já estava lá, só entra se ele pediu.
            if all || lines.iter().filter(|l| wrote.contains(l.as_str())).count() * 2 >= lines.len() {
                out.push(Rush { path: path.clone(), lines });
            }
        }
    }
    out
}

fn short(s: &str) -> String {
    let mut t: String = s.chars().take(90).collect();
    if t.len() < s.len() {
        t.push('…');
    }
    t
}

pub fn nudge(rushes: &[Rush]) -> String {
    let mut s = String::from("[Conferência do app] Há trechos com fala atrás de fala, sem cena em volta. É o que mais incomoda ele nas histórias. Reescreva cada um agora com edit_file, trocando o trecho inteiro, da primeira à última fala:\n");
    for r in rushes.iter().take(8) {
        s.push_str(&format!("\n- {}: {} falas, de \"{}\" até \"{}\"", r.path, r.lines.len(), short(&r.lines[0]), short(&r.lines[r.lines.len() - 1])));
    }
    if rushes.len() > 8 {
        s.push_str(&format!("\n- e mais {} trechos parecidos, que você vai encontrar nos mesmos arquivos", rushes.len() - 8));
    }
    s.push_str("\n\nDesenvolver não é pendurar um gesto em cada fala, nem encher de adjetivo. É escrever o que acontece entre uma fala e outra: o que a pessoa faz com o corpo e com as coisas do lugar, o que percebe, o que quer e não diz, como a fala muda o outro, o que o ambiente está fazendo. Junte ou corte falas que só repetem a mesma ideia. Mantenha os fatos, a voz de cada personagem e a ordem dos acontecimentos, e use as fichas. Uma troca rápida, de duas ou três falas, continua valendo quando a tensão pede. Se ele pediu mesmo só falas, como num roteiro, deixe como está.\n\nDepois escreva de novo o aviso final para ele, sem falar desta conferência.");
    s
}

pub fn note(rushes: &[Rush]) -> String {
    let r = &rushes[0];
    let more = if rushes.len() > 1 { format!(" e em mais {}", rushes.len() - 1) } else { String::new() };
    format!("Ainda há falas seguidas com pouca cena em {}, a partir de \"{}\"{more}.", r.path, short(&r.lines[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texto de teste com o mesmo ritmo do caso que ele mostrou.
    const HIS: &str = include_str!("../tests/falas-corridas.md");
    /// O mesmo momento com a cena em volta das falas.
    const GOOD: &str = include_str!("../tests/cena-desenvolvida.md");

    #[test]
    fn acha_as_falas_corridas() {
        let r = rushed(HIS);
        assert_eq!(r.len(), 2, "{r:#?}");
        assert!(r[0][0].starts_with("— Ele já deve") && r[0][1] == "— O que é isso?");
        assert_eq!(r[0].last().unwrap(), "— Prometi e vou.");
        assert_eq!(r[1].last().unwrap(), "— Não.");
    }

    #[test]
    fn cena_desenvolvida_passa() {
        assert_eq!(rushed(GOOD), Vec::<Vec<String>>::new());
    }

    #[test]
    fn aspas_contam_e_o_resto_nao() {
        assert_eq!(rushed("“Vai?”\n\n“Vou.”\n\n“Agora?”\n\n“Agora”, disse ela.").len(), 1);
        assert!(rushed("- item\n- item\n- item\n- item\n- item").is_empty());
        assert!(rushed("```\n— a\n— b\n— c\n— d\n```").is_empty());
        assert!(rushed("— Vai?\n\n— Vou.\n\n— Agora?").is_empty());
        assert!(rushed("— Vai?\n\n— Vou.\n\n---\n\n— Agora?\n\n— Já.").is_empty());
    }
}
