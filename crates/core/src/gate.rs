//! Conferência feita pelo app antes de aceitar que uma tarefa terminou.
//!
//! O modelo pode dizer que fez algo sem ter feito. Aqui vale só o que as ferramentas registraram.

use crate::truth;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Disse algo específico que o ledger de recibos e o disco não confirmam.
    UnverifiedClaim,
    /// Disse que gravou, mas nenhuma gravação aconteceu.
    ClaimedWithoutDoing,
    /// Gravou arquivos e não atualizou a memória do projeto depois.
    MemoryBehind,
    /// Na conversa, prometeu fazer e não começou trabalho nenhum.
    PromisedWithoutStarting,
    /// No Chat, ele pediu um projeto, ou ela disse que ia transformar, e a conversa continua solta.
    ProjectNotMade,
    /// O trabalho terminou dizendo o que ainda vai fazer.
    StoppedAtPromise,
    /// O pedido era de mexer em alguma coisa, e nada mudou. Não importa com que palavras ela contou.
    NothingDone,
    /// Mandou no chat um texto longo que parece ser o próprio arquivo pedido.
    LongTextInChat,
}

pub struct Facts<'a> {
    pub request: &'a str,
    pub reply: &'a str,
    pub wrote_files: bool,
    /// Alguma ferramenta que altera algo (arquivo, memória ou ficha) deu certo.
    pub changed_anything: bool,
    /// Algo ficou mesmo diferente por causa desta tarefa, conferido no conteúdo.
    pub acted: bool,
    /// Leu ou procurou alguma coisa.
    pub read: bool,
    /// Ele topou o que ela ofereceu, ou o que tinha pedido na mensagem anterior.
    pub agreed: bool,
    pub memory_updated_after_write: bool,
    /// Resposta de conversa, em que o trabalho pesado vai para segundo plano.
    pub front: bool,
    /// A conversa ainda é solta, da área Chat.
    pub loose: bool,
    /// Nesta resposta ela começou, ajustou, pausou ou mandou um trabalho.
    pub work_started: bool,
    /// Há um trabalho em segundo plano rodando no projeto.
    pub work_running: bool,
    /// O projeto já tem gravações de tarefas anteriores, das quais ela pode estar falando.
    pub past_writes: bool,
    /// Afirmações específicas sem recibo correspondente, calculadas pelo ledger.
    pub unverified: &'a [String],
}

/// Falas de quem já está fazendo. "Vou" mais verbo é tratado à parte, em `plan`.
const ONGOING: &[&str] = &[
    "tô escrevendo", "to escrevendo", "estou escrevendo", "tô fazendo", "estou fazendo", "tô criando",
    "estou criando", "tô trabalhando", "estou trabalhando", "já comecei", "comecei a", "começando agora",
    "deixa comigo", "pode deixar", "é pra já", "mãos à obra", "já volto", "te aviso quando", "aviso quando terminar",
];

/// Depois de "vou": o que se cumpre na própria fala, sem trabalho nenhum.
const TALK: &[&str] = &[
    "contar", "explicar", "dizer", "falar", "responder", "perguntar", "sugerir", "ser", "estar", "ter", "ficar",
    "esperar", "aguardar", "adorar", "amar", "gostar", "querer", "precisar", "poder", "conseguir", "saber",
    "mostrar", "avisar", "resumir", "listar", "ajudar", "confessar", "admitir", "repetir", "citar", "concordar",
    "discordar", "mentir", "pensar", "torcer", "chutar", "apostar", "chamar", "por",
];
/// O que se cumpre guardando na memória ou nas fichas.
const KEEP: &[&str] = &["anotar", "guardar", "salvar", "registrar", "lembrar", "gravar", "atualizar"];
const FILLER: &[&str] = &[
    "já", "ja", "agora", "te", "lhe", "me", "logo", "só", "so", "mesmo", "então", "também", "tambem", "primeiro", "aqui", "lá", "la", "isso", "tudo", "sim",
];
/// Frase que depende dele ainda não é promessa.
const IF: &[&str] = &["se você", "se voce", "se quiser", "se tu", "se vc", "se preferir", "caso você", "quer que", "assim que você", "quando você"];

#[derive(PartialEq, Clone, Copy)]
enum Plan { Work, This, Move, Keep }

/// "Vou fazer isso agora": o que ela disse que vai fazer, com qualquer verbo.
fn plan(reply: &str) -> Option<Plan> {
    let low = reply.to_lowercase();
    let mut other = None;
    for phrase in low.split_inclusive(['.', '!', '?', '\n', ';', ':']) {
        if phrase.ends_with('?') || IF.iter().any(|w| has_word_start(phrase, w)) {
            continue;
        }
        let words: Vec<&str> = phrase.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(|w| !w.is_empty()).collect();
        for (i, _) in words.iter().enumerate().filter(|(_, w)| **w == "vou") {
            if i > 0 && matches!(words[i - 1], "não" | "nao" | "nem" | "nunca") {
                continue;
            }
            let Some(verb) = words[i + 1..].iter().find(|w| !FILLER.contains(w)) else { continue };
            // "fazê-lo", "criá-la" e "te-mandar" ficam com o verbo da frente.
            let action = ["ar", "er", "ir", "or", "ôr"].iter().any(|e| verb.ends_with(e)) || verb.contains("-l");
            if !action || TALK.contains(verb) {
                continue;
            }
            if moves(phrase, false) {
                other = Some(Plan::Move);
            } else if *verb == "fazer" && words.iter().skip_while(|w| *w != verb).nth(1) == Some(&"isso") {
                other = Some(Plan::This);
            } else if !KEEP.contains(verb) {
                return Some(Plan::Work);
            } else {
                other = other.or(Some(Plan::Keep));
            }
        }
    }
    other
}

/// A frase fala em transformar a conversa em projeto? `ask` aceita também os jeitos de pedir que, na
/// boca dela, querem dizer trabalhar no projeto ("vou criar o projeto do contador").
fn moves(phrase: &str, ask: bool) -> bool {
    const MOVE: &[&str] = &["transform", "convert", "vira", "virar", "passa", "pass", "leva", "muda", "joga", "manda"];
    const NEW: &[&str] = &["cria um projeto", "crie um projeto", "criar um projeto", "abre um projeto", "abrir um projeto", "faz um projeto", "faz disso um projeto", "novo projeto com"];
    let place = ["projeto", "projetos", "workspace"].iter().any(|w| has_word_start(phrase, w));
    place && (MOVE.iter().any(|w| has_word_start(phrase, w)) || (ask && NEW.iter().any(|w| has_word_start(phrase, w))))
}

/// Ele pediu para a conversa virar projeto?
pub fn asks_project(request: &str) -> bool {
    request.to_lowercase().split_inclusive(['.', '!', '?', '\n', ';']).any(|p| {
        moves(p, true) && !["não", "nao", "como", "nem", "já", "projeto novo"].iter().any(|w| p.split_whitespace().take(3).any(|x| x == *w))
    })
}

/// Sobrou na fala dela um trabalho que ainda precisa começar? "Vou fazer isso" é o próprio pedido, e
/// quando o pedido era virar projeto não há trabalho nenhum a abrir.
pub fn plans_work(request: &str, reply: &str) -> bool {
    match plan(reply) {
        Some(Plan::Work) => true,
        Some(Plan::This) => !asks_project(request),
        _ => false,
    }
}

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

/// A frase promete algo que ainda não aconteceu?
pub fn promises(sentence: &str) -> bool {
    plan(sentence).is_some() || says(sentence, ONGOING) || truth::moving_on(sentence)
}

/// O pedido é de produção (escrever, criar, montar, atualizar), e não só conversa ou leitura?
pub fn asks_work(request: &str) -> bool {
    let low = request.to_lowercase();
    PRODUCE.iter().any(|p| has_word_start(&low, p))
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
    if !f.unverified.is_empty() {
        return Some(Rule::UnverifiedClaim);
    }
    let asked = asks_work(f.request);
    let hands = f.agreed || truth::needs_hands(f.request);
    let said: Vec<&str> = truth::spans(f.reply).into_iter().map(|r| f.reply[r].trim()).filter(|s| hands || !truth::intro(s)).collect();
    let did: Vec<String> = said.iter().filter_map(|s| truth::did(s)).collect();
    // Qualquer verbo serve: "escureci", "troquei". Anotar um combinado se cumpre com a memória.
    if !f.acted && !f.work_started && (hands || asked) && did.iter().any(|v| !f.changed_anything || !truth::KEPT.contains(&v.as_str())) {
        return Some(Rule::ClaimedWithoutDoing);
    }
    // "Já terminei o capítulo 1" é verdade se o registro mostra gravações e ele só perguntou.
    if !f.changed_anything && said.iter().any(|s| claims_work(s)) && (asked || !f.past_writes) {
        return Some(Rule::ClaimedWithoutDoing);
    }
    // Anotar na memória cumpre "vou guardar isso", mas não cumpre "vou criar o app".
    let next = plan(f.reply);
    if f.front && f.loose && (next == Some(Plan::Move) || asks_project(f.request)) {
        return Some(Rule::ProjectNotMade);
    }
    let left = match next {
        Some(Plan::Move) => false,
        Some(Plan::Work | Plan::This) => plans_work(f.request, f.reply),
        Some(Plan::Keep) => !f.changed_anything,
        None => (!f.changed_anything && !f.work_running && says(f.reply, ONGOING))
            || ((!f.front || hands && !f.work_running) && said.iter().any(|s| truth::moving_on(s))),
    };
    if f.front && !f.work_started && left {
        return Some(Rule::PromisedWithoutStarting);
    }
    if !f.front && left {
        return Some(Rule::StoppedAtPromise);
    }
    if !f.wrote_files && f.reply.chars().count() > 2500 && asked {
        return Some(Rule::LongTextInChat);
    }
    if !f.acted && !truth::admits(f.reply) {
        let idle = if f.front {
            hands && !f.work_started && !f.reply.contains('?')
        } else {
            hands || !f.read
        };
        if idle {
            return Some(Rule::NothingDone);
        }
    }
    if f.wrote_files && !f.memory_updated_after_write {
        return Some(Rule::MemoryBehind);
    }
    None
}

impl Rule {
    /// Quantas vezes o app devolve antes de decidir sozinho.
    pub fn chances(self) -> u8 {
        match self {
            Rule::UnverifiedClaim | Rule::ClaimedWithoutDoing | Rule::StoppedAtPromise => 2,
            _ => 1,
        }
    }

    pub fn nudge(self) -> &'static str {
        match self {
            Rule::UnverifiedClaim => "[Conferência do app] Sua resposta afirma algo que o registro e o disco não confirmam. Faça agora o que falta com as ferramentas, sem repetir a afirmação. Se alguma parte não der para fazer, termine dizendo exatamente o que ficou pendente e por quê. A resposta anterior não será mostrada.",
            Rule::ClaimedWithoutDoing => "[Conferência do app] Sua resposta dá a entender que algo foi feito, mas o registro do app mostra que nenhuma ferramenta gravou nada nesta tarefa. Se o trabalho foi pedido, faça agora com as ferramentas (na conversa, comece com start_work). Se você falava de algo feito antes, ou se não era para gravar nada, escreva a resposta inteira de novo deixando isso claro. A resposta anterior não será mostrada.",
            Rule::NothingDone => "[Conferência do app] Ele pediu para mexer em alguma coisa, e o app não viu nada mudar. Faça agora com as ferramentas (na conversa, start_work, ou adjust_work se o assunto já está num trabalho rodando). Se não der para fazer, diga claramente que não fez e por quê. Se o pedido se cumpre só com a conversa, responda a ele de novo sem dar a entender que algo mudou. A resposta anterior não será mostrada.",
            Rule::LongTextInChat => "[Conferência do app] Você mandou um texto longo no chat e nada foi gravado. Se esse texto é conteúdo do projeto, grave agora no arquivo certo, completo, e atualize a memória e as fichas (na conversa, use start_work e peça para gravar o texto que você acabou de mandar). Se era só conversa ou explicação, responda apenas \"ok\".",
            Rule::PromisedWithoutStarting => "[Conferência do app] Você disse que ia fazer, mas nenhum trabalho começou. Faça agora, nesta resposta: para criar ou mudar arquivos, chame start_work; se era só olhar algo, leia e já responda. Não peça licença nem diga de novo que vai fazer. Se isso já está num trabalho rodando, ou se não era uma promessa, responda apenas \"ok\".",
            Rule::ProjectNotMade => "[Conferência do app] Ele quer que esta conversa vire um projeto, e ela ainda não virou. Chame make_workspace agora, sem pedir licença: escolha você o nome e escreva nas instruções tudo que já foi combinado. A tela dele vai junto para o projeto. Se já há o que fazer, chame também start_work nesta mesma resposta. Se ele não pediu isso, responda apenas \"ok\".",
            Rule::StoppedAtPromise => "[Conferência do app] Você terminou dizendo o que ainda vai fazer, mas este é o trabalho em que se faz. Faça agora, com as ferramentas, até o fim do pedido. Só escreva o aviso final quando não faltar nada; se algo do pedido não der para fazer, diga o quê e por quê.",
            Rule::MemoryBehind => "[Conferência do app] Os arquivos foram gravados, mas a memória do projeto ainda não reflete isso. Chame update_memory com o status, o que ficou feito, o que falta e onde paramos. Se surgiram ou mudaram personagens, lugares, regras ou decisões, chame também save_records. Depois termine com uma frase curta.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(request: &'a str, reply: &'a str) -> Facts<'a> {
        Facts { request, reply, wrote_files: false, changed_anything: false, acted: false, read: false, agreed: false, memory_updated_after_write: false, front: false, loose: false, work_started: false, work_running: false, past_writes: false, unverified: &[] }
    }

    #[test]
    fn pega_mentira() {
        assert_eq!(check(&facts("faz o cap 1", "Prontinho, amor! Escrevi o capítulo 1.")), Some(Rule::ClaimedWithoutDoing));
        assert_eq!(check(&facts("salva", "O arquivo foi criado em cap1.md")), Some(Rule::ClaimedWithoutDoing));
    }

    #[test]
    fn afirmacao_sem_recibo_especifico_nao_passa() {
        let issues = vec!["arquivo esperado sem gravação verificada: biblia.md".to_string()];
        let mut f = facts("cria a estrutura", "Criei tudo.");
        f.changed_anything = true;
        f.wrote_files = true;
        f.unverified = &issues;
        assert_eq!(check(&f), Some(Rule::UnverifiedClaim));
    }

    #[test]
    fn nao_acusa_conversa() {
        let talk = |request, reply| check(&Facts { front: true, ..facts(request, reply) });
        assert_eq!(talk("oi", "Oi! Ainda não escrevi nada, quer que eu comece?"), None);
        assert_eq!(talk("e aí", "Tudo certo por aqui, e com você?"), None);
        assert_eq!(talk("ideia?", "Que tal um herói que descreveria o mar?"), None);
        // No trabalho, terminar sem mexer em nada nem dizer por quê nunca é resposta.
        assert_eq!(check(&facts("Criar o menu", "O menu tem três opções bonitas.")), Some(Rule::NothingDone));
        assert_eq!(check(&facts("Criar o menu", "Não consegui criar o menu: falta a pasta.")), None);
    }

    #[test]
    fn promessa_vazia() {
        let mut f = facts("faz o cap 2", "Deixa comigo, já vou escrever!");
        f.front = true;
        assert_eq!(check(&f), Some(Rule::PromisedWithoutStarting));
        f.work_started = true;
        assert_eq!(check(&f), None);
        f.reply = "Vou te contar o que eu acho dele.";
        f.work_started = false;
        assert_eq!(check(&f), Some(Rule::NothingDone), "ele pediu o capítulo, não a opinião");
        f.request = "o que achou do cap 1?";
        assert_eq!(check(&f), None);
    }

    #[test]
    fn promessa_com_qualquer_verbo() {
        let promised = |reply: &str, kept: bool| {
            let f = Facts { front: true, changed_anything: kept, ..facts("e aí, bora?", reply) };
            check(&f) == Some(Rule::PromisedWithoutStarting)
        };
        for r in ["Vou fazer isso agora!", "Perfeito, já vou preparar a tela.", "Vou agora mesmo ajustar o menu.", "Entendi. Vou configurá-la hoje.", "Tá, vou dar uma olhada nisso."] {
            assert!(promised(r, false), "{r}");
            assert!(promised(r, true), "memória não cumpre: {r}");
        }
        for r in ["Vou ser sincera: gostei.", "Vou te explicar como funciona.", "Se você quiser, vou criar outra.", "Não vou mexer em nada.", "Vou ao ponto: está bom.", "Quer saber o que eu vou escrever?"] {
            assert!(!promised(r, false), "{r}");
        }
        // Conversa real que passava batida: nada começou.
        let real = "É exatamente isso: vamos construir a base sólida passo a passo.\n\nVou iniciar o nosso primeiro trabalho em segundo plano para criar a estrutura inicial em HTML. Assim que a prévia estiver pronta, você já consegue abrir e testar no Lumna!\n\nVou lá estruturar!";
        assert!(promised(real, true) && promised("Vou lá estruturar!", false));
        assert!(promised("Vou guardar isso.", false) && !promised("Vou guardar isso.", true));
    }

    #[test]
    fn pedido_de_projeto_no_chat() {
        for r in ["transforma isso em projeto", "Beleza, faz isso virar projeto", "passa pra projetos", "muda pro chat de projetos", "cria um projeto com essa ideia", "dá pra transformar em projeto?"] {
            assert!(asks_project(r), "{r}");
        }
        for r in ["não transforma em projeto ainda", "como eu passo pra projetos?", "o que você acha do projeto?", "faz um app contador"] {
            assert!(!asks_project(r), "{r}");
        }
        let mut f = facts("pode sim", "Vou transformar em projeto agora!");
        (f.front, f.loose) = (true, true);
        assert_eq!(check(&f), Some(Rule::ProjectNotMade));
        f.loose = false;
        assert_eq!(check(&f), None);
        f.request = "transforma em projeto";
        f.reply = "Vou fazer isso agora!";
        assert_eq!(check(&f), None);
        // Virou projeto e ficou devendo o trabalho.
        f.reply = "Virou projeto! Agora vou montar a primeira tela.";
        assert_eq!(check(&f), Some(Rule::PromisedWithoutStarting));
    }

    #[test]
    fn trabalho_nao_termina_em_promessa() {
        let mut f = facts("Criar o menu", "Vou criar o menu agora.");
        assert_eq!(check(&f), Some(Rule::StoppedAtPromise));
        f.wrote_files = true;
        (f.changed_anything, f.acted) = (true, true);
        f.memory_updated_after_write = true;
        assert_eq!(check(&f), Some(Rule::StoppedAtPromise));
        f.reply = "O menu está em menu.html, com três opções.";
        assert_eq!(check(&f), None);
    }

    #[test]
    fn pode_falar_do_que_ja_foi_feito() {
        let mut f = Facts { front: true, ..facts("terminou?", "Terminei sim, escrevi o capítulo 1.") };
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
        assert_eq!(check(&Facts { front: true, ..facts("o que você acha disso?", &long) }), None);
    }

    #[test]
    fn exige_memoria_em_dia() {
        let mut f = facts("faz", "Pronto, escrevi cap1.md");
        f.wrote_files = true;
        (f.changed_anything, f.acted) = (true, true);
        assert_eq!(check(&f), Some(Rule::MemoryBehind));
        f.memory_updated_after_write = true;
        assert_eq!(check(&f), None);
    }
}
