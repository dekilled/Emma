//! Importa provedores de um arquivo .md ou .xml, e impede que chaves escritas em arquivos cheguem ao modelo.
//! Nenhum erro daqui repete o conteúdo do arquivo, para uma chave nunca ir parar na tela ou num registro.

use crate::model::{Model, Provider};
use crate::{api, err, Engine, Error, Result};
use serde_json::{json, Value};

pub const TEMPLATE: &str = "\
# Provedores do Lumna

Troque a chave de exemplo pela sua, salve e importe em Configurações.
Depois guarde este arquivo em lugar seguro, fora das pastas de projeto.

## Primeiro provedor

- Nome: Minha Anthropic
- Provedor: Anthropic
- Chave de API: COLE_SUA_CHAVE_AQUI

Para pôr mais de um, repita as três linhas acima, uma embaixo da outra.

Provedores que o app já conhece: Anthropic, OpenAI, OpenRouter, Venice, Gemini, Groq, DeepSeek, Mistral, xAI e Ollama. Só para a voz: ElevenLabs e Fish Audio.
Outro serviço compatível com OpenAI precisa também da linha \"Endereço\", com o endereço da API.
A linha \"Modelo\" é opcional e leva o preço em dólar por milhão de tokens: nome do modelo; entrada; saída.
";

/// Nomes aceitos, tipo e endereço de cada serviço conhecido.
const KNOWN: [(&[&str], &str, &str, &str); 12] = [
    (&["anthropic", "claude"], "Anthropic", "anthropic", "https://api.anthropic.com"),
    (&["openrouter"], "OpenRouter", "openai", "https://openrouter.ai/api/v1"),
    (&["venice", "veniceai"], "Venice", "openai", "https://api.venice.ai/api/v1"),
    (&["gemini", "google", "googlegemini"], "Gemini", "openai", "https://generativelanguage.googleapis.com/v1beta/openai"),
    (&["groq"], "Groq", "openai", "https://api.groq.com/openai/v1"),
    (&["deepseek"], "DeepSeek", "openai", "https://api.deepseek.com/v1"),
    (&["mistral", "mistralai"], "Mistral", "openai", "https://api.mistral.ai/v1"),
    (&["xai", "grok"], "xAI", "openai", "https://api.x.ai/v1"),
    (&["ollama"], "Ollama", "openai", "http://localhost:11434/v1"),
    (&["fishaudio", "fish"], "Fish Audio", "fish", "https://api.fish.audio"),
    (&["elevenlabs", "eleven", "11labs"], "ElevenLabs", "elevenlabs", "https://api.elevenlabs.io"),
    (&["openai", "chatgpt"], "OpenAI", "openai", "https://api.openai.com/v1"),
];

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Name,
    Service,
    Key,
    Url,
    Model,
}

#[derive(Default)]
struct Entry {
    name: String,
    service: String,
    key: String,
    url: String,
    models: Vec<String>,
}

impl Entry {
    fn slot(&mut self, f: Field) -> Option<&mut String> {
        match f {
            Field::Name => Some(&mut self.name),
            Field::Service => Some(&mut self.service),
            Field::Key => Some(&mut self.key),
            Field::Url => Some(&mut self.url),
            Field::Model => None,
        }
    }
    fn is_empty(&self) -> bool {
        [&self.name, &self.service, &self.key, &self.url].iter().all(|s| s.is_empty()) && self.models.is_empty()
    }
}

/// Junta os campos na ordem em que aparecem. Um campo repetido começa outro provedor.
#[derive(Default)]
struct Entries(Vec<Entry>);

impl Entries {
    fn next(&mut self) {
        if self.0.last().is_none_or(|e| !e.is_empty()) {
            self.0.push(Entry::default());
        }
    }
    fn put(&mut self, f: Field, value: &str) {
        let v = value.trim().trim_matches(['"', '\'', '<', '>']).trim().to_string();
        if v.is_empty() {
            return;
        }
        if self.0.is_empty() || self.0.last_mut().and_then(|e| e.slot(f)).is_some_and(|s| !s.is_empty()) {
            self.next();
        }
        let e = self.0.last_mut().expect("há sempre um provedor aberto");
        match e.slot(f) {
            Some(s) => *s = v,
            None => e.models.push(v),
        }
    }
}

/// Só letras e números, sem acento: "Chave de API", "chave_api" e "chaveApi" ficam parecidos.
fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => Some('a'),
            'é' | 'ê' => Some('e'),
            'í' => Some('i'),
            'ó' | 'ô' | 'õ' => Some('o'),
            'ú' => Some('u'),
            'ç' => Some('c'),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

fn field(label: &str) -> Option<Field> {
    Some(match plain(label).as_str() {
        "nome" | "name" | "apelido" => Field::Name,
        "provedor" | "provider" | "servico" | "service" | "empresa" | "tipo" | "type" => Field::Service,
        "chave" | "chavedeapi" | "chavedaapi" | "chaveapi" | "apikey" | "api" | "key" | "token" => Field::Key,
        "endereco" | "enderecodaapi" | "url" | "baseurl" | "apiurl" => Field::Url,
        "modelo" | "model" => Field::Model,
        _ => return None,
    })
}

fn markdown(text: &str) -> Vec<Entry> {
    let mut out = Entries::default();
    // Rótulo sozinho na linha: o valor vem na seguinte.
    let mut waiting = None;
    for raw in text.lines() {
        let line = raw.replace(['*', '`'], "");
        let title = line.trim_start().starts_with('#');
        let line = line.trim().trim_start_matches(['#', '-', '+', '>', '|', ' ']).trim_end_matches(['|', ' ']);
        if line.is_empty() {
            continue;
        }
        let pair = line.split_once([':', '=', '|']).and_then(|(l, v)| Some((field(l)?, v)));
        if let Some((f, v)) = pair {
            out.put(f, v);
            waiting = v.trim().is_empty().then_some(f);
        } else if let Some(f) = field(line) {
            waiting = Some(f);
        } else if title {
            out.next();
            waiting = None;
        } else if let Some(f) = waiting.take() {
            out.put(f, line);
        }
    }
    out.0
}

fn xml(text: &str) -> Result<Vec<Entry>> {
    let doc = roxmltree::Document::parse(text).map_err(|e| {
        Error(format!("O XML tem um erro perto da linha {}. Confira se todas as etiquetas abrem e fecham.", e.pos().row))
    })?;
    if doc.root_element().tag_name().name() == "emma" {
        return err("Este arquivo é a configuração completa da Emma. Importe em Configurações, Personalidade.");
    }
    let mut out = Entries::default();
    for n in doc.descendants().filter(|n| n.is_element()) {
        let leaf = !n.children().any(|c| c.is_element());
        let twin = n.prev_siblings().skip(1).any(|s| s.is_element() && s.tag_name() == n.tag_name());
        if twin && (!leaf || n.attributes().len() > 0) {
            out.next();
        }
        for a in n.attributes() {
            if let Some(f) = field(a.name()) {
                out.put(f, a.value());
            }
        }
        if let (true, Some(f)) = (leaf, field(n.tag_name().name())) {
            out.put(f, n.text().unwrap_or(""));
        }
    }
    Ok(out.0)
}

fn entries(text: &str) -> Result<Vec<Entry>> {
    let text = text.trim_start_matches('\u{feff}').trim();
    let mut all = if text.starts_with('<') { xml(text)? } else { markdown(text) };
    all.retain(|e| !e.is_empty());
    Ok(all)
}

fn looks_like_key(s: &str) -> bool {
    s.len() >= 16 && s.chars().all(|c| c.is_ascii_graphic()) && s.chars().any(|c| c.is_ascii_digit())
}

/// Arquivo de provedores com chave de verdade dentro. A Emma não lê esses.
pub fn holds_key(text: &str) -> bool {
    entries(text).is_ok_and(|all| all.iter().any(|e| looks_like_key(&e.key)))
}

struct Ready {
    provider: Provider,
    key: String,
    models: Vec<(String, f64, f64)>,
}

fn check(e: Entry) -> Result<Ready> {
    let service = plain(if e.service.is_empty() { &e.name } else { &e.service });
    let known = KNOWN.iter().find(|k| k.0.contains(&service.as_str()));
    let label = [&e.name, &e.service].into_iter().find(|s| !s.is_empty()).cloned();
    // Se a chave foi parar na linha do nome, ela não pode aparecer no erro.
    let shown = match &label {
        Some(l) if !looks_like_key(l) => format!("\"{l}\""),
        _ => "Um dos provedores".into(),
    };
    let (kind, url) = match (known, e.url.is_empty()) {
        (Some(k), true) => (k.2, k.3.to_string()),
        (Some(k), false) => (k.2, e.url),
        (None, false) => ("openai", e.url),
        (None, true) => {
            return err(format!("{shown}: não conheço esse provedor. Confira o nome ou acrescente a linha \"Endereço\" com o endereço da API."))
        }
    };
    let url = url.trim_end_matches('/').to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return err(format!("{shown}: o endereço precisa começar com https:// ou http://."));
    }
    let local = ["http://localhost", "http://127.", "http://192.168.", "http://10."].iter().any(|h| url.starts_with(h));
    if e.key.is_empty() && !(kind == "openai" && local) {
        return err(format!("{shown}: falta a linha \"Chave de API\"."));
    }
    if plain(&e.key).contains("colesuachave") {
        return err(format!("{shown}: a chave ainda é a de exemplo. Troque pela sua e importe de novo."));
    }
    if !e.key.chars().all(|c| c.is_ascii_graphic()) {
        return err(format!("{shown}: a chave tem espaço ou letra que não pode. Copie de novo do site do provedor."));
    }
    let mut models = vec![];
    for m in &e.models {
        let parts: Vec<_> = m.split(';').map(str::trim).collect();
        let price = |i: usize| parts.get(i).and_then(|p| p.replace(',', ".").parse::<f64>().ok()).filter(|p| p.is_finite() && *p >= 0.0);
        match (parts[0].is_empty(), price(1), price(2)) {
            (false, Some(i), Some(o)) => models.push((parts[0].to_string(), i, o)),
            _ => return err(format!("{shown}: a linha \"Modelo\" precisa dos preços, assim: nome do modelo; entrada; saída.")),
        }
    }
    let name = label.or(known.map(|k| k.1.into())).unwrap_or_else(|| "Provedor".into());
    Ok(Ready { provider: Provider { id: String::new(), name, kind: kind.into(), base_url: url }, key: e.key, models })
}

/// Cadastra todos os provedores do arquivo, ou nenhum se algum estiver errado.
pub fn import(e: &std::sync::Arc<Engine>, text: &str) -> Result<Value> {
    load(e, entries(text)?)
}

/// Nome do serviço conhecido, e se o endereço é o de fábrica dele.
pub fn service_of(p: &Provider) -> (Option<&'static str>, bool) {
    if let Some(k) = KNOWN.iter().find(|k| k.2 == p.kind && k.3 == p.base_url) {
        return (Some(k.1), true);
    }
    // Endereço próprio: sem o serviço, a importação trataria como compatível com OpenAI.
    (KNOWN.iter().find(|k| k.2 == p.kind && p.kind != "openai").map(|k| k.1), false)
}

/// Para a configuração completa: cadastra só quem veio com chave e devolve quem ainda está sem nenhuma.
pub fn import_filled(e: &std::sync::Arc<Engine>, text: &str) -> Result<(Vec<String>, Vec<String>)> {
    let (bare, mut full): (Vec<_>, Vec<_>) = xml(text)?.into_iter().filter(|x| !x.is_empty()).partition(|x| x.key.is_empty() || plain(&x.key).contains("colesuachave"));
    let mut missing = vec![];
    for b in bare {
        let name = if b.name.is_empty() { b.service.clone() } else { b.name.clone() };
        let mut ready = false;
        for p in e.db.providers()?.iter().filter(|p| plain(&p.name) == plain(&name)) {
            ready |= e.secrets.get(&p.id)?.is_some() || p.base_url.starts_with("http://");
        }
        // Serviço na própria rede costuma não ter chave.
        if !ready && b.url.starts_with("http://") {
            full.push(Entry { name, service: String::new(), key: String::new(), url: b.url, models: b.models });
        } else if !ready && !looks_like_key(&name) {
            missing.push(name);
        }
    }
    if full.is_empty() {
        return Ok((vec![], missing));
    }
    let done = load(e, full)?;
    Ok((done.as_array().into_iter().flatten().filter_map(|d| d["name"].as_str().map(String::from)).collect(), missing))
}

fn load(e: &std::sync::Arc<Engine>, all: Vec<Entry>) -> Result<Value> {
    if !all.iter().any(|x| !x.key.is_empty() || !x.service.is_empty()) {
        return err("Não achei nenhum provedor neste arquivo. Ele precisa das linhas Nome, Provedor e Chave de API.");
    }
    let ready = all.into_iter().map(check).collect::<Result<Vec<_>>>()?;
    let mut done = vec![];
    for mut r in ready {
        let same: Vec<_> = e.db.providers()?.into_iter().filter(|p| p.base_url == r.provider.base_url).collect();
        let mut old = same.iter().find(|p| plain(&p.name) == plain(&r.provider.name));
        // O Anthropic que vem de fábrica, ainda sem chave, é o lugar natural da primeira importação.
        for p in &same {
            if old.is_none() && e.secrets.get(&p.id)?.is_none() {
                old = Some(p);
            }
        }
        if let Some(p) = old {
            r.provider.id = p.id.clone();
        }
        let saved: Provider = serde_json::from_value(api::dispatch(e, "provider_save", &json!({"provider": r.provider, "key": r.key}))?)?;
        let models = e.db.models()?;
        // Segunda conta no mesmo serviço começa com os mesmos modelos. Os do Claude servem em qualquer endereço.
        let all = e.db.providers()?;
        let twin = same.first().or_else(|| all.iter().find(|p| p.kind == "anthropic" && saved.kind == "anthropic" && p.id != saved.id));
        if let (None, Some(twin)) = (old, twin) {
            for m in models.iter().filter(|m| m.provider_id == twin.id) {
                e.db.save_model(&Model { id: crate::db::new_id(), provider_id: saved.id.clone(), ..m.clone() })?;
            }
        }
        let claude = saved.kind == "anthropic";
        for (name, price_in, price_out) in r.models {
            let id = e.db.models()?.into_iter().find(|m| m.provider_id == saved.id && m.name == name).map(|m| m.id);
            e.db.save_model(&Model {
                id: id.unwrap_or_else(crate::db::new_id),
                provider_id: saved.id.clone(),
                name,
                price_in,
                price_out,
                price_cache_read: if claude { price_in * 0.1 } else { price_in },
                price_cache_write: if claude { price_in * 1.25 } else { price_in },
                max_output: if claude { 32000 } else { 8000 },
                reasoning: claude,
            })?;
        }
        let has_model = crate::voice::only_voice(&saved.kind) || e.db.models()?.iter().any(|m| m.provider_id == saved.id);
        done.push(json!({"name": saved.name, "has_model": has_model}));
    }
    Ok(json!(done))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "sk-ant-abc123_DEF-456-xyz=";

    fn one(text: &str) -> (String, String, String, String) {
        let mut all = entries(text).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(all.len(), 1, "{text}");
        let r = check(all.remove(0)).unwrap_or_else(|e| panic!("{e}"));
        (r.provider.name, r.provider.kind, r.provider.base_url, r.key)
    }

    #[test]
    fn jeitos_de_escrever() {
        let want = ("Minha".into(), "anthropic".into(), "https://api.anthropic.com".into(), KEY.into());
        for text in [
            format!("- Nome: Minha\n- Provedor: Anthropic\n- Chave de API: {KEY}"),
            format!("nome = Minha\r\nprovedor = claude\r\nchave = \"{KEY}\"\r\n"),
            format!("# Provedor\n\n**Nome:** Minha\n**Provedor**: anthropic\n**Chave da API:** `{KEY}`"),
            format!("| Campo | Valor |\n|---|---|\n| Nome | Minha |\n| Provedor | Anthropic |\n| Chave | {KEY} |"),
            format!("## Nome\nMinha\n\n## Provedor\nAnthropic\n\n## Chave de API\n\n```\n{KEY}\n```"),
            format!("\u{feff}<?xml version=\"1.0\"?><provedor><nome>Minha</nome><provedor>Anthropic</provedor><chave_api>{KEY}</chave_api></provedor>"),
            format!("<provedores><provedor nome=\"Minha\" tipo=\"anthropic\" chave=\"{KEY}\"/></provedores>"),
            format!("<provedor nome=\"Minha\" servico=\"anthropic\"><chave>\n  {KEY}\n</chave></provedor>"),
        ] {
            assert_eq!(one(&text), want, "{text}");
        }
    }

    #[test]
    fn varios_no_mesmo_arquivo() {
        let md = format!("Nome: A\nProvedor: Anthropic\nChave: {KEY}\nNome: B\nProvedor: Venice\nChave: {KEY}2\nModelo: m; 0,2; 0,9");
        let x = format!("<l><p><chave>{KEY}</chave><provedor>Anthropic</provedor></p><p><nome>B</nome><provedor>Venice</provedor><chave>{KEY}2</chave><modelo>m; 0.2; 0.9</modelo></p></l>");
        for text in [md, x] {
            let all: Vec<_> = entries(&text).unwrap().into_iter().map(|e| check(e).unwrap_or_else(|e| panic!("{e}"))).collect();
            assert_eq!(all.len(), 2, "{text}");
            assert_eq!(all[1].provider.base_url, "https://api.venice.ai/api/v1");
            assert_eq!(all[1].models, [("m".to_string(), 0.2, 0.9)]);
        }
    }

    #[test]
    fn erros_claros_e_sem_a_chave() {
        let fail = |t: &str| entries(t).and_then(|v| v.into_iter().map(check).collect::<Result<Vec<_>>>()).err().expect("devia recusar").0;
        assert!(fail(TEMPLATE).contains("exemplo"));
        assert!(fail(&format!("Provedor: Zebra\nChave: {KEY}")).contains("Endereço"));
        assert!(fail("Provedor: Anthropic").contains("Chave de API"));
        assert!(fail(&format!("Provedor: Venice\nChave: {KEY}\nModelo: m")).contains("preços"));
        for t in [format!("<a><chave>{KEY}</a>"), format!("Nome: {KEY}"), format!("Provedor: Anthropic\nChave: {KEY} {KEY}")] {
            assert!(!fail(&t).contains(KEY));
        }
    }

    #[test]
    fn historia_nao_e_arquivo_de_chave() {
        assert!(holds_key(&format!("Provedor: Anthropic\nChave: {KEY}")));
        for t in ["Nome: Lívia\nChave: a do farol, enferrujada", "# Capítulo 1\n\nEla disse: abre.", TEMPLATE, "<html><body>oi</body></html>"] {
            assert!(!holds_key(t), "{t}");
        }
    }
}
