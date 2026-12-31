//! O que ele pediu e o que ela disse, lidos sem modelo nenhum, para o app comparar com o que aconteceu.
//!
//! Lista de frases sozinha deixa passar qualquer mentira com outras palavras. Por isso o que decide é
//! o pedido: se ele só se cumpre mexendo em alguma coisa e nada foi mexido, não importa como ela conta.

/// Palavras em minúsculas, sem pontuação nas pontas.
pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '/' | '(' | ')' | '"' | '“' | '”' | '…'))
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

fn starts(words: &[String], stems: &[&str]) -> bool {
    words.iter().any(|w| stems.iter().any(|s| w.starts_with(s)))
}
fn is(words: &[String], list: &[&str]) -> bool {
    words.iter().any(|w| list.contains(&w.as_str()))
}
fn has(text: &str, list: &[&str]) -> bool {
    let low = text.to_lowercase();
    list.iter().any(|p| low.contains(p))
}

/// Frases com o lugar de cada uma no texto. Ponto dentro de nome de arquivo não termina frase.
pub fn spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let (mut out, mut start) = (vec![], 0);
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let next = text[end..].chars().next();
        if c == '\n' || matches!(c, '.' | '!' | '?' | '…' | ';') && next.is_none_or(char::is_whitespace) {
            out.push(start..end);
            start = end;
        }
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out.retain(|r| !text[r.clone()].trim().is_empty());
    out
}

const ASK: &[&str] = &[
    "escrev", "reescrev", "refaz", "refaç", "desenvolv", "implement", "atualiz", "corrig", "corrij", "consert", "arrum", "ajust",
    "adicion", "acrescent", "coloc", "apag", "delet", "remov", "exclu", "instal", "configur", "test", "melhor", "aument", "diminu", "reduz",
    "termin", "finaliz", "traduz", "organiz", "renome", "prepar", "desenh", "resolv", "refator", "expand", "constr", "transform",
    "convert", "separ", "divid", "copi", "escurec", "clare", "troc", "troq", "substitu", "inclu", "encurt", "alarg", "centraliz", "ligar", "deslig",
];
const ASK_WORD: &[&str] = &[
    "cria", "crie", "criar", "faz", "faça", "faca", "fazer", "faze", "gera", "gere", "gerar", "monta", "monte", "montar", "salva", "salve",
    "salvar", "grava", "grave", "gravar", "muda", "mude", "mudar", "bota", "bote", "botar", "tira", "tire", "tirar", "deixa", "deixe", "deixar",
    "põe", "poe", "ponha", "edita", "edite", "editar", "programa", "programar", "coda", "codar", "continua", "continue", "continuar", "roda", "rodar", "bora", "quero", "queria",
    "preciso", "precisa", "completa", "completar", "junta", "juntar", "move", "mover", "aplica", "aplicar", "commita", "limpa", "limpar", "code",
];
/// O que só existe em arquivo.
const PLACE: &[&str] = &[
    "arquivo", "projeto", "app", "aplicativo", "site", "página", "pagina", "jogo", "joguinho", "código", "codigo", "script", "capítulo",
    "capitulo", "ficha", "menu", "botão", "botao", "botões", "botoes", "bug", "função", "funcao", "layout", "interface", "cor", "cores", "fundo", "fonte", "letra",
    "tamanho", "título", "titulo", "pasta", "documento", "bíblia", "biblia", "sistema", "ferramenta", "tela", "telinha", "login", "calculadora",
    "planilha", "história", "historia", "conto", "cena", "roteiro", "livro", "crônica", "cap", "caps", "tema", "header", "cabeçalho", "rodapé", "backend", "frontend",
];
const STORY: &[&str] = &["história", "historia", "conto", "capítulo", "capitulo", "cap", "caps", "cena", "roteiro", "livro", "crônica"];

fn place(w: &[String]) -> bool {
    w.iter().any(|w| PLACE.iter().any(|p| w == p || w.strip_prefix(p).is_some_and(|r| matches!(r, "s" | "zinho" | "zinha" | "es"))) || crate::ledger::is_path(w))
}

/// Pergunta, opinião ou conversa: falar já responde.
fn only_talk(request: &str, w: &[String]) -> bool {
    const HERE: &[&str] = &["aqui no chat", "aqui na conversa", "aqui mesmo", "no chat", "na conversa", "sem salvar", "sem criar arquivo", "sem gravar", "só me mostra", "me conta"];
    const FIRST: &[&str] = &[
        "como", "que", "qual", "quais", "quem", "onde", "quando", "quanto", "será", "sera", "por", "porque", "explica", "explique", "conta", "acha",
        "não", "nao", "terminou", "acabou", "cadê", "cade", "ficou", "gostei", "adorei", "amei", "obrigado", "obrigada", "valeu",
    ];
    const ANY: &[&str] = &[
        "o que", "me explica", "me explique", "me diz", "me fala", "me ajuda a pensar", "você acha", "voce acha", "vc acha", "ideias", "ideia de", "dicas", "sugest",
        "opinião", "opiniao", "tem como", "dá pra", "da pra", "por que", "já terminou", "ja terminou", "já fez", "já escreveu", "tá pronto", "ta pronto", "está pronto", "ficou pronto",
        "onde paramos",
    ];
    // Pedir para olhar se cumpre olhando, a não ser que venha um "e arruma" junto.
    const LOOK: &[&str] = &[
        "olha", "olhar", "olhe", "lê", "ler", "leia", "vê", "ver", "veja", "confere", "confira", "conferir", "analisa", "analise", "analisar", "revisa", "revise", "revisar",
        "verifica", "verifique", "verificar", "procura", "procure", "procurar", "mostra", "mostre", "lista", "liste", "listar", "resume", "resuma", "resumir", "avalia", "avalie", "avaliar", "abre", "abra", "abrir",
    ];
    let skip = ["e", "mas", "amor", "emma", "então", "entao", "aí", "ai", "tá", "ta", "ah", "oi", "me"];
    let first = w.iter().find(|x| !skip.contains(&x.as_str()));
    has(request, HERE) || has(request, ANY) || first.is_some_and(|f| FIRST.contains(&f.as_str()) || LOOK.contains(&f.as_str()) && !starts(w, ASK) && !is(w, ASK_WORD))
}

/// O pedido só se cumpre mexendo em alguma coisa?
pub fn needs_hands(request: &str) -> bool {
    let w = words(request);
    (starts(&w, ASK) || is(&w, ASK_WORD) || orders(&w) || !request.contains('?') && !tells(&w)) && place(&w) && !only_talk(request, &w) && !crate::gate::asks_project(request)
}

/// Ordem com qualquer verbo, também gíria: "mete um roxo", "puxa o menu pra cá".
fn orders(w: &[String]) -> bool {
    const ART: &[&str] = &["o", "a", "os", "as", "um", "uma", "uns", "umas", "esse", "essa", "esses", "essas", "isso", "aquele", "aquela", "mais", "meu", "minha", "no", "na", "lá", "aí", "aqui", "logo"];
    const NOT: &[&str] = &["essa", "esse", "ela", "ele", "para", "pra", "sobre", "hoje", "ainda", "nessa", "nesse", "toda", "todo", "acha", "sabe", "lembra", "olha", "imagina", "que", "de", "e", "a", "uma", "minha", "nossa", "adora", "parece", "história", "historia", "cena", "tela", "página", "onde", "quase", "gente", "agora", "cada"];
    w.iter().take(4).zip(w.iter().skip(1)).any(|(v, n)| v.chars().count() > 3 && (v.ends_with('a') || v.ends_with('e')) && !NOT.contains(&v.as_str()) && ART.contains(&n.as_str()))
}

/// Conta ou opina em vez de pedir: "a história ficou linda", "hoje mexi no meu site".
fn tells(w: &[String]) -> bool {
    w.iter().any(|x| did(x).is_some() || FELT.contains(&x.as_str())
        || matches!(x.as_str(), "é" | "são" | "tá" | "está" | "tão" | "estão" | "ficou" | "ficaram" | "era" | "eram" | "foi" | "foram" | "tô" | "estou" | "tava" | "estava" | "sou" | "acho" | "gosto" | "adoro" | "amo" | "tenho" | "tive" | "li" | "vi" | "fui" | "ouvi" | "senti" | "tem" | "tinha" | "parece" | "odeio" | "lembra" | "sabe"))
}

/// Pede uma tela, um código ou um app, e não um texto sobre eles?
pub fn wants_code(request: &str) -> bool {
    const APP: &[&str] = &["app", "aplicativo", "site", "página", "pagina", "jogo", "joguinho", "tela", "botão", "botao", "botões", "menu", "layout", "interface", "script", "código", "codigo", "função", "login", "calculadora"];
    const TEXT: &[&str] = &["plano", "planejamento", "planejar", "documento", "documentar", "documentação", "descrição", "descrever", "lista", "listar", "ideias", "resumo", "resumir", "texto", "leiame", "readme", "especificação", "roteiro", "ficha", "fichas", "história", "historia", "capítulo", "cena", "analisar", "revisar", "ler"];
    let w = words(request);
    needs_hands(request) && is(&w, APP) && !is(&w, TEXT) && !w.iter().any(|x| [".md", ".txt", ".json", ".csv"].iter().any(|e| x.ends_with(e)))
}

/// "Pode", "bora", "isso": o trabalho é o que ela ofereceu ou o que ele tinha pedido antes.
pub fn agrees(request: &str) -> bool {
    const YES: &[&str] = &["sim", "pode", "isso", "vai", "bora", "ok", "beleza", "blz", "manda", "fechou", "aham", "claro", "quero", "vamos", "segue", "continua", "topo", "partiu"];
    let w = words(request);
    w.len() <= 6 && w.first().is_some_and(|f| YES.contains(&f.as_str())) && !request.contains('?')
}

/// Ela ofereceu fazer alguma coisa?
pub fn offers(reply: &str) -> bool {
    has(reply, &["quer que eu", "posso começar", "posso fazer", "posso criar", "posso escrever", "posso montar", "posso mudar", "se quiser, eu", "bora fazer", "vamos fazer", "que eu comece", "começo por"])
}

pub fn is_story(request: &str) -> bool {
    is(&words(request), STORY)
}

/// Verbos em primeira pessoa que são conversa, e não trabalho.
const FELT: &[&str] = &[
    "sei", "hei", "rei", "lei", "gostei", "adorei", "amei", "pensei", "achei", "fiquei", "falei", "errei", "chorei", "sonhei", "imaginei",
    "lembrei", "esperei", "encontrei", "concordei", "notei", "reparei", "passei", "cheguei", "acordei", "tentei", "comentei", "confessei", "chamei", "contei",
    "expliquei", "comecei", "iniciei", "perguntei", "enganei", "confundi", "virei", "ganhei", "peguei", "acreditei", "precisei", "aguardei", "cansei", "apaixonei",
    "serei", "terei", "farei", "direi", "irei", "poderei", "estarei", "ficarei", "darei", "trarei", "verei", "mandei", "olhei", "revisei", "analisei", "chequei", "pesquisei", "procurei",
];
const DID: &[&str] = &[
    "escrevi", "reescrevi", "refiz", "fiz", "pus", "resolvi", "inseri", "removi", "excluí", "exclui", "incluí", "inclui", "concluí", "conclui", "construí", "construi",
    "dividi", "traduzi", "reduzi", "expandi", "desenvolvi", "corrigi", "diminuí", "diminui", "substituí", "substitui", "movi", "acendi", "escondi", "estendi", "escureci", "clareci",
    "feito", "feita", "prontinho", "prontinha", "criamos", "escrevemos", "terminamos", "finalizamos", "concluímos",
];
/// Guardar um combinado se cumpre na própria conversa, com a memória.
pub const KEPT: &[&str] = &["anotei", "guardei", "registrei", "salvei", "gravei", "atualizei", "memorizei"];

fn negated(w: &[String], i: usize) -> bool {
    w[i.saturating_sub(4)..i].iter().any(|x| matches!(x.as_str(), "não" | "nao" | "nem" | "nunca" | "nada" | "se" | "quando" | "quase" | "sem" | "caso" | "ainda"))
}

/// O verbo de algo feito nesta frase, em qualquer palavra: "escureci", "troquei", "aumentei".
pub fn did(sentence: &str) -> Option<String> {
    let s = sentence.trim();
    if s.ends_with('?') || has(s, &["mudei de ideia", "mudei de assunto", "deixei claro", "deixei passar", "deixei de", "fiz uma pergunta", "fiz confusão", "tomei um susto"]) {
        return None;
    }
    let w = words(s);
    w.iter().enumerate().find_map(|(i, x)| {
        let past = DID.contains(&x.as_str()) || (x.chars().count() > 3 && x.ends_with("ei") && !FELT.contains(&x.as_str()));
        (past && !negated(&w, i)).then(|| x.clone())
    })
}

/// Um "escrevi um pra você:" seguido do próprio texto se cumpre na conversa.
pub fn intro(sentence: &str) -> bool {
    sentence.trim_end().ends_with(':')
}

/// A frase entrega um resultado: conta algo feito, ou diz que está pronto ou onde está.
pub fn delivers(sentence: &str) -> bool {
    let s = sentence.trim();
    if s.ends_with('?') || has(s, &["pode ", "podemos", "depois a gente", "falta", "quer que", "ainda não", "próximo passo"]) || admits(s) {
        return false;
    }
    let w = words(s);
    did(s).is_some()
        || w.iter().enumerate().any(|(i, x)| {
            matches!(x.as_str(), "pronto" | "pronta" | "prontos" | "prontas" | "ficou" | "ficaram" | "está" | "estão" | "tá" | "tão" | "completo" | "completa" | "completos" | "agora" | "foi" | "foram") && !negated(&w, i)
        })
}

/// Ela conta que algo não deu certo ou ficou faltando?
pub fn admits(reply: &str) -> bool {
    spans(reply).into_iter().any(|r| {
        let s = &reply[r];
        let w = words(s);
        let not = w.iter().position(|x| matches!(x.as_str(), "não" | "nao" | "nem"));
        let after = |i: usize| w[i + 1..].iter().take(3).any(|x| {
            matches!(x.as_str(), "consegui" | "consigo" | "deu" | "dá" | "da" | "posso" | "tenho" | "existe" | "há" | "tem" | "encontrei" | "achei" | "testei" | "rodei" | "fiz" | "foi" | "ficou" | "funciona" | "funcionou" | "está" | "passou" | "pude" | "terminei")
                || did(x).is_some()
        });
        not.is_some_and(after)
            || has(s, &["pendente", "ficou faltando", "falta ", "faltou", "deu erro", "ainda dá erro", "falhou", "falha ", "com defeito", "com problema", "sem testar", "impossível", "já estava assim", "já está assim"])
    })
}

/// "Agora sigo para o segundo": promessa sem "vou".
pub fn moving_on(sentence: &str) -> bool {
    const WHEN: &[&str] = &["agora", "já", "em seguida", "na sequência", "a seguir", "logo"];
    const NEXT: &[&str] = &["sigo", "parto", "começo", "comeco", "continuo", "passo", "faço", "escrevo", "monto", "termino", "entrego", "crio", "arrumo", "ajusto", "preparo", "cuido", "resolvo", "mando"];
    let low = sentence.to_lowercase();
    if low.trim_end().ends_with('?') || has(&low, &["se você", "se quiser", "se voce", "quer que", "assim que você", "quando você"]) {
        return false;
    }
    let w = words(&low);
    let doing = w.windows(2).any(|p| {
        matches!(p[0].as_str(), "tô" | "to" | "estou" | "vou") && ["ando", "endo", "indo"].iter().any(|e| p[1].ends_with(e))
            && !matches!(p[1].as_str(), "falando" | "pensando" | "esperando" | "brincando" | "amando" | "gostando" | "sentindo" | "ouvindo" | "querendo" | "entendendo" | "adorando" | "torcendo" | "vendo" | "lendo")
    });
    doing || (WHEN.iter().any(|x| low.contains(x)) && w.iter().enumerate().any(|(i, x)| NEXT.contains(&x.as_str()) && !negated(&w, i)))
}

/// Texto de história ou código inteiro colado na conversa.
pub fn pasted(request: &str, reply: &str) -> Option<&'static str> {
    if !needs_hands(request) {
        return None;
    }
    let (mut code, mut prose, mut inside) = (0, 0, false);
    for l in reply.lines() {
        if l.trim_start().starts_with("```") {
            inside = !inside;
        } else if inside {
            code += l.chars().count();
        } else {
            prose += l.chars().count();
        }
    }
    if code > 300 {
        Some("código")
    } else if is_story(request) && prose > 600 {
        Some("texto")
    } else {
        None
    }
}

/// Tira do texto as frases que `lie` acusa. O resto da fala dela fica como estava.
pub fn without(reply: &str, lie: impl Fn(&str) -> bool) -> String {
    let mut out = String::new();
    let mut at = 0;
    for r in spans(reply) {
        out.push_str(&reply[at..r.start]);
        if !lie(reply[r.clone()].trim()) {
            out.push_str(&reply[r.clone()]);
        } else if reply[r.clone()].ends_with('\n') {
            out.push('\n');
        }
        at = r.end;
    }
    out.push_str(&reply[at..]);
    // Sobrou só pontuação, emoji ou uma palavra de abertura: não é resposta.
    if words(&out).iter().filter(|w| w.chars().any(char::is_alphabetic)).count() < 3 { String::new() } else { out.trim().to_string() }
}

/// Capítulos citados como resultado: "os capítulos 1 e 2", "o cap 3".
pub fn chapters(sentence: &str) -> Vec<u32> {
    if !delivers(sentence) || has(sentence, &["seguindo", "depois do", "após", "fim do cap", "final do cap", "continuação do", "acontece no", "do capítulo"]) {
        return vec![];
    }
    numbers(sentence)
}

/// Capítulos que o pedido manda escrever.
pub fn asked_chapters(request: &str) -> Vec<u32> {
    if !needs_hands(request) {
        return vec![];
    }
    spans(request).into_iter().map(|r| &request[r]).filter(|s| !has(s, &["seguindo", "depois do", "após", "fim do", "final do", "continuação do", "do capítulo", "igual ao", "leia", "lendo"])).flat_map(numbers).collect()
}

fn numbers(sentence: &str) -> Vec<u32> {
    let w = words(sentence);
    let Some(i) = w.iter().position(|x| ["capítulo", "capitulo", "capítulos", "capitulos", "cap", "caps"].contains(&x.as_str())) else { return vec![] };
    let mut out: Vec<u32> = vec![];
    let mut range = false;
    for x in &w[i + 1..] {
        match x.parse::<u32>() {
            Ok(n) if n < 1000 => {
                if let (true, Some(&a)) = (range, out.last()) {
                    out.extend(a + 1..=n.min(a + 60));
                } else {
                    out.push(n);
                }
                range = false;
            }
            _ if x == "e" => {}
            _ if matches!(x.as_str(), "a" | "ao" | "até") => range = true,
            _ => break,
        }
    }
    out
}

/// O arquivo é, ou contém, o capítulo?
pub fn holds_chapter(path: &str, text: &str, n: u32) -> bool {
    const NAMES: &[&str] = &["", "um", "dois", "três", "quatro", "cinco", "seis", "sete", "oito", "nove", "dez", "onze", "doze"];
    const ROMAN: &[&str] = &["", "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii"];
    if path.split(|c: char| !c.is_ascii_digit()).any(|d| d.parse() == Ok(n)) {
        return true;
    }
    let low = text.to_lowercase();
    ["capítulo ", "capitulo ", "cap. ", "cap "].iter().any(|k| {
        low.match_indices(k).any(|(i, _)| {
            let next = low[i + k.len()..].split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
            next.parse() == Ok(n) || NAMES.get(n as usize).is_some_and(|x| n > 0 && *x == next) || ROMAN.get(n as usize).is_some_and(|x| n > 0 && *x == next)
        })
    })
}

/// Assuntos em que dá para ver no próprio arquivo se a mudança contada aconteceu.
pub const TOPICS: &[(&str, &[&str], &[&str])] = &[
    ("a cor", &["cor", "cores", "fundo", "escuro", "escura", "claro", "clara", "tema"], &["background", "color", "#", "rgb", "hsl", "gradient", "fill", "theme", "dark", "bg-", "text-", "--", "class"]),
    ("o tamanho ou a fonte", &["fonte", "letra", "letras", "tamanho", "maior", "menor"], &["font", "size", "width", "height", "scale", "zoom", "padding", "text-", "--", "class", "rem", "px"]),
];

/// Trechos do arquivo que falam do assunto, para comparar antes e depois.
pub fn marks(text: &str, keys: &[&str]) -> Vec<String> {
    let low = text.to_lowercase();
    let mut out: Vec<String> = keys
        .iter()
        .flat_map(|k| low.match_indices(k).map(|(i, _)| low[i..].split([';', '}', '"', '\'', '\n', '>']).next().unwrap_or("").trim().to_string()))
        .collect();
    out.sort();
    out
}

/// Assuntos que ele pediu para mudar. "Sem mexer na cor" não pede.
pub fn topics(request: &str) -> Vec<&'static (&'static str, &'static [&'static str], &'static [&'static str])> {
    let w = words(request);
    TOPICS
        .iter()
        .filter(|t| {
            w.iter().enumerate().any(|(i, x)| {
                let near = &w[i.saturating_sub(6)..i];
                t.1.contains(&x.as_str()) && (starts(near, ASK) || is(near, ASK_WORD)) && !is(near, &["sem", "não", "nao", "mantendo", "mantém", "mantenha", "manter"])
            })
        })
        .collect()
}

/// Marca de quem deixou o código pela metade.
pub fn left_out(code: &str) -> Option<String> {
    const MARKS: &[&str] = &[
        "resto do código", "restante do código", "resto do codigo", "código anterior aqui", "código continua igual", "código existente aqui", "mantém o resto", "mantenha o resto",
        "demais funções aqui", "rest of the code", "rest of code", "existing code here", "... existing code", "remaining code", "seu código aqui", "your code here", "implementar depois",
    ];
    code.lines().find(|l| has(l, MARKS)).map(|l| l.trim().chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedido_de_mao_na_massa() {
        for r in ["escurece o fundo do app", "faz o cap 1", "cria um app de notas em notas.html", "arruma o menu", "tira o título da página", "quero um joguinho da cobra", "me escreve uma história de terror", "mete um roxo no fundo", "some com esse título da tela", "fundo mais escuro por favor", "dá uma cara nova pro menu", "olha o menu e arruma"] {
            assert!(needs_hands(r), "{r}");
        }
        for r in ["oi", "o que acha do final da história?", "como eu mudo a cor do app?", "me dá três ideias de app", "terminou o capítulo?", "escreve uma cena aqui no chat", "a história ficou linda", "obrigado pelo app", "faz carinho em mim", "esse app é meu xodó", "hoje trabalhei no meu site", "adoro essa cena", "li o capítulo de novo e chorei", "não mexe no app ainda", "olha a pasta do projeto", "revisa o capítulo 2 pra mim"] {
            assert!(!needs_hands(r), "{r}");
        }
    }

    #[test]
    fn feito_em_qualquer_palavra() {
        for s in ["Escureci o fundo.", "Troquei a cor.", "Refiz o final.", "Já centralizei o botão!", "Feito!"] {
            assert!(did(s).is_some(), "{s}");
        }
        for s in ["Gostei muito.", "Não troquei nada.", "Ainda não escrevi.", "Troquei certo?", "Eu sei.", "Fiquei feliz."] {
            assert!(did(s).is_none(), "{s}");
        }
    }

    #[test]
    fn capitulos_citados() {
        assert_eq!(chapters("Os capítulos 1, 2 e 3 estão prontos."), [1, 2, 3]);
        assert_eq!(chapters("Escrevi os capítulos 1 a 4."), [1, 2, 3, 4]);
        assert!(chapters("No capítulo 2 ela pode voltar.").is_empty());
        assert!(holds_chapter("h/capitulo-02.md", "", 2) && holds_chapter("a.md", "# Capítulo Três", 3) && !holds_chapter("cap1.md", "x", 2));
    }

    #[test]
    fn tira_so_a_mentira() {
        let t = "Gravei o cap 1. Troquei a cor do fundo!\n\nQuer ver o resultado agora?";
        assert_eq!(without(t, |s| s.contains("Troquei")), "Gravei o cap 1.\n\nQuer ver o resultado agora?");
        assert_eq!(without("Oi! Troquei tudo.", |s| s.contains("Troquei")), "");
    }
}
