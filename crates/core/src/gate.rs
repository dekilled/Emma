//! Conferência feita pelo app antes de aceitar que uma tarefa terminou.
//!
//! O modelo pode dizer que fez algo sem ter feito. Aqui vale só o que as ferramentas registraram.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Disse que gravou, mas nenhuma gravação aconteceu.
    ClaimedWithoutDoing,
    /// Gravou arquivos e não atualizou a memória do projeto depois.
    MemoryBehind,
    /// Na conversa, prometeu fazer e não começou trabalho nenhum.
    PromisedWithoutStarting,
    /// Mandou no chat um texto longo que parece ser o próprio arquivo pedido.
    LongTextInChat,
}

pub struct Facts<'a> {
    pub request: &'a str,
    pub reply: &'a str,
    pub wrote_files: bool,
    /// Alguma ferramenta que altera algo (arquivo, memória ou ficha) deu certo.
    pub changed_anything: bool,
    pub memory_updated_after_write: bool,
    /// Resposta de conversa, em que o trabalho pesado vai para segundo plano.
    pub front: bool,
    /// Há um trabalho em segundo plano rodando no projeto.
    pub work_running: bool,
    /// O projeto já tem gravações de tarefas anteriores, das quais ela pode estar falando.
    pub past_writes: bool,
}

const PROMISES: &[&str] = &[
    "vou escrever", "vou criar", "vou gravar", "vou fazer", "vou montar", "vou começar", "vou atualizar",
    "vou salvar", "vou arrumar", "vou corrigir", "vou reescrever", "vou continuar", "vou desenvolver",
    "tô escrevendo", "to escrevendo", "estou escrevendo", "tô fazendo", "estou fazendo", "tô criando",
    "estou criando", "tô trabalhando", "estou trabalhando", "já comecei", "comecei a", "deixa comigo",
    "te aviso quando", "aviso quando terminar",
];

const CLAIMS: &[&str] = &[
    "escrevi", "salvei", "criei", "gravei", "atualizei", "registrei", "adicionei", "corrigi",
    "implementei", "arquivo criado", "arquivo salvo", "arquivo atualizado", "arquivos criados",
    "arquivos atualizados", "está salvo", "tá salvo", "ta salvo", "foi salvo", "foi criado",
    "foram criados", "foi atualizado", "já está pronto", "já tá pronto", "prontinho",
    "tudo pronto", "tudo salvo",
];

const PRODUCE: &[&str] = &[
    "escrev", "cria", "crie", "faz", "faça", "faca", "gera", "gere", "mont", "desenvolv",
    "continu", "implement", "manda ver", "bora", "próximo cap", "proximo cap", "code", "coda",
    "salv", "atualiz",
];

fn has_word_start(text: &str, needle: &str) -> bool {
    text.match_indices(needle)
        .any(|(i, _)| !text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric()))
}

pub fn claims_work(reply: &str) -> bool {
    says(reply, CLAIMS)
}

fn says(reply: &str, list: &[&str]) -> bool {
    let low = reply.to_lowercase();
    list.iter().any(|c| {
        low.match_indices(c).any(|(i, _)| {
            let before = &low[..i];
            let word = !before.chars().next_back().is_some_and(|c| c.is_alphanumeric());
            let tail: Vec<&str> = before.split_whitespace().rev().take(3).collect();
            let negated = tail.iter().any(|w| matches!(*w, "não" | "nao" | "nem" | "nada" | "se" | "quando"));
            word && !negated
        })
    })
}

pub fn check(f: &Facts) -> Option<Rule> {
    let low = f.request.to_lowercase();
    let asked = PRODUCE.iter().any(|p| has_word_start(&low, p));
    // "Já terminei o capítulo 1" é verdade se o registro mostra gravações e ele só perguntou.
    if !f.changed_anything && claims_work(f.reply) && (asked || !f.past_writes) {
        return Some(Rule::ClaimedWithoutDoing);
    }
    if f.front && !f.changed_anything && !f.work_running && says(f.reply, PROMISES) {
        return Some(Rule::PromisedWithoutStarting);
    }
    if !f.wrote_files && f.reply.chars().count() > 2500 && asked {
        return Some(Rule::LongTextInChat);
    }
    if f.wrote_files && !f.memory_updated_after_write {
        return Some(Rule::MemoryBehind);
    }
    None
}

impl Rule {
    pub fn nudge(self) -> &'static str {
        match self {
            Rule::ClaimedWithoutDoing => "[Conferência do app] Sua resposta dá a entender que algo foi feito, mas o registro do app mostra que nenhuma ferramenta gravou nada nesta tarefa. Se o trabalho foi pedido, faça agora com as ferramentas (na conversa, comece com start_work). Se você falava de algo feito antes, ou se não era para gravar nada, escreva a resposta inteira de novo deixando isso claro. A resposta anterior não será mostrada.",
            Rule::LongTextInChat => "[Conferência do app] Você mandou um texto longo no chat e nada foi gravado. Se esse texto é conteúdo do projeto, grave agora no arquivo certo, completo, e atualize a memória e as fichas (na conversa, use start_work e peça para gravar o texto que você acabou de mandar). Se era só conversa ou explicação, responda apenas \"ok\".",
            Rule::PromisedWithoutStarting => "[Conferência do app] Você disse que ia fazer, mas nenhum trabalho começou. Se ele pediu isso, chame start_work agora. Se não era uma promessa, responda apenas \"ok\".",
            Rule::MemoryBehind => "[Conferência do app] Os arquivos foram gravados, mas a memória do projeto ainda não reflete isso. Chame update_memory com o status, o que ficou feito, o que falta e onde paramos. Se surgiram ou mudaram personagens, lugares, regras ou decisões, chame também save_records. Depois termine com uma frase curta.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(request: &'a str, reply: &'a str) -> Facts<'a> {
        Facts { request, reply, wrote_files: false, changed_anything: false, memory_updated_after_write: false, front: false, work_running: false, past_writes: false }
    }

    #[test]
    fn pega_mentira() {
        assert_eq!(check(&facts("faz o cap 1", "Prontinho, amor! Escrevi o capítulo 1.")), Some(Rule::ClaimedWithoutDoing));
        assert_eq!(check(&facts("salva", "O arquivo foi criado em cap1.md")), Some(Rule::ClaimedWithoutDoing));
    }

    #[test]
    fn nao_acusa_conversa() {
        assert_eq!(check(&facts("oi", "Oi! Ainda não escrevi nada, quer que eu comece?")), None);
        assert_eq!(check(&facts("e aí", "Tudo certo por aqui, e com você?")), None);
        assert_eq!(check(&facts("ideia?", "Que tal um herói que descreveria o mar?")), None);
    }

    #[test]
    fn promessa_vazia() {
        let mut f = facts("faz o cap 2", "Deixa comigo, já vou escrever!");
        f.front = true;
        assert_eq!(check(&f), Some(Rule::PromisedWithoutStarting));
        f.work_running = true;
        assert_eq!(check(&f), None);
        f.reply = "Vou te contar o que eu acho dele.";
        f.work_running = false;
        assert_eq!(check(&f), None);
    }

    #[test]
    fn pode_falar_do_que_ja_foi_feito() {
        let mut f = facts("terminou?", "Terminei sim, escrevi o capítulo 1.");
        assert_eq!(check(&f), Some(Rule::ClaimedWithoutDoing));
        f.past_writes = true;
        assert_eq!(check(&f), None);
        f.request = "faz o capítulo 2";
        assert_eq!(check(&f), Some(Rule::ClaimedWithoutDoing));
    }

    #[test]
    fn texto_longo_no_chat() {
        let long = "Era uma vez. ".repeat(300);
        assert_eq!(check(&facts("bora, escreve o capítulo", &long)), Some(Rule::LongTextInChat));
        assert_eq!(check(&facts("o que você acha disso?", &long)), None);
    }

    #[test]
    fn exige_memoria_em_dia() {
        let mut f = facts("faz", "Pronto, escrevi cap1.md");
        f.wrote_files = true;
        f.changed_anything = true;
        assert_eq!(check(&f), Some(Rule::MemoryBehind));
        f.memory_updated_after_write = true;
        assert_eq!(check(&f), None);
    }
}
