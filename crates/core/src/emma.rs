//! Quem a Emma é: uma personalidade só, que vale em tudo, e especialidades que entram e saem.
//! Tudo isso, mais voz, limites e provedores, vai e volta num arquivo XML. Chave nunca sai no arquivo.

use crate::db::{new_id, Db};
use crate::model::Profile;
use crate::{err, keys, voice, Engine, Error, Result};
use serde_json::{json, Value};
use std::sync::Arc;

pub const EFFORTS: [(&str, &str); 3] = [("low", "baixo"), ("medium", "medio"), ("high", "alto")];

pub fn personality(db: &Db) -> Result<String> {
    Ok(db.setting("personality")?.unwrap_or_default())
}

pub fn state(db: &Db) -> Result<Value> {
    let get = |k: &str| db.setting(k).map(Option::unwrap_or_default);
    Ok(json!({"personality": get("personality")?, "model_id": get("base_model_id")?, "effort": get("base_effort")?}))
}

pub fn save(db: &Db, personality: &str, model_id: &str, effort: &str) -> Result<()> {
    check_effort(effort)?;
    db.set_setting("personality", personality.trim())?;
    db.set_setting("base_model_id", model_id)?;
    db.set_setting("base_effort", effort)
}

fn check_effort(v: &str) -> Result<()> {
    if v.is_empty() || EFFORTS.iter().any(|e| e.0 == v) { Ok(()) } else { err("Esforço desconhecido. Use baixo, medio ou alto.") }
}

pub fn save_skill(db: &Db, mut p: Profile) -> Result<Profile> {
    p.name = p.name.trim().into();
    p.persona = p.persona.trim().into();
    p.model_id = p.model_id.filter(|m| !m.is_empty());
    if p.name.is_empty() {
        return err("Dê um nome para a especialidade.");
    }
    if db.profiles()?.iter().any(|o| o.id != p.id && same(&o.name, &p.name)) {
        return err(format!("Já existe uma especialidade chamada {}.", p.name));
    }
    check_effort(&p.effort)?;
    if p.id.is_empty() {
        p.id = new_id();
    }
    db.save_profile(&p)?;
    Ok(p)
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Modelo e esforço que valem: os da especialidade ou, se ela não escolheu, os gerais.
pub fn resolve(db: &Db, p: &Profile) -> Result<(Option<String>, String)> {
    let models = db.models()?;
    let live = |id: String| models.iter().any(|m| m.id == id).then_some(id);
    let model = p.model_id.clone().and_then(live).or(db.setting("base_model_id")?.and_then(live));
    let effort = [p.effort.clone(), db.setting("base_effort")?.unwrap_or_default(), "high".into()].into_iter().find(|e| !e.is_empty());
    Ok((model, effort.unwrap_or_default()))
}

/// A especialidade de conversa é a automática: ela conversa e escolhe a de cada trabalho.
pub fn auto(p: &Profile) -> bool {
    p.key == "chat"
}

/// Esforço de um trabalho. O "baixo" de fábrica da conversa é para responder rápido, não para trabalhar.
pub fn work_effort(db: &Db, p: &Profile) -> Result<String> {
    let own = if auto(p) && p.effort == "low" { String::new() } else { p.effort.clone() };
    Ok(resolve(db, &Profile { effort: own, ..p.clone() })?.1)
}

/// Até a versão 4 cada perfil repetia a personalidade inteira. O começo igual em todos vira a personalidade
/// e o resto fica na especialidade. Se cada um começa de um jeito, vale a do primeiro e nenhum texto se perde.
pub fn split(db: &Db) -> Result<()> {
    let mut all = db.profiles()?;
    if all.is_empty() || db.setting("personality")?.is_some() {
        return Ok(());
    }
    let texts: Vec<String> = all.iter().map(|p| p.persona.trim().to_string()).collect();
    let mut common = common_start(&texts);
    if common.chars().count() < 30 {
        common = texts[0].clone();
    }
    let model = all[0].model_id.clone();
    for (p, t) in all.iter_mut().zip(&texts) {
        p.persona = t.strip_prefix(common.as_str()).unwrap_or(t).trim().into();
        if p.model_id == model {
            p.model_id = None;
        }
        db.save_profile(p)?;
    }
    save(db, &common, &model.unwrap_or_default(), "high")
}

/// Começo igual em todos os textos, cortado no fim de uma frase.
fn common_start(texts: &[String]) -> String {
    let first = &texts[0];
    let n = first.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|&n| texts.iter().all(|t| t.get(..n) == first.get(..n))).last().unwrap_or(0);
    if texts.iter().all(|t| t.len() == n) {
        return first.clone();
    }
    let cut = |t: &str| t.is_empty() || t.starts_with(char::is_whitespace);
    let end = first[..n].char_indices().filter(|(_, c)| ".!?\n".contains(*c)).map(|(i, c)| i + c.len_utf8()).filter(|&i| texts.iter().all(|t| cut(&t[i..]))).last();
    first[..end.unwrap_or(0)].trim().into()
}

fn esc(s: &str) -> String {
    // O XML 1.0 não aceita outros caracteres de controle nem escapados.
    let s: String = s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Tudo o que está configurado agora, pronto para editar e importar de volta.
pub fn export(e: &Engine) -> Result<String> {
    let db = &e.db;
    let (models, providers) = (db.models()?, db.providers()?);
    let model = |id: &str| models.iter().find(|m| m.id == id).map(|m| esc(&m.name)).unwrap_or_default();
    let effort = |v: &str| EFFORTS.iter().find(|x| x.0 == v).map_or("", |x| x.1);
    let base = state(db)?;
    let text = |k: &str| base[k].as_str().unwrap_or("").to_string();
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!-- Configuração da Emma. Mude o que quiser e importe no app, em Configurações, Personalidade.
     O que você apagar daqui fica no app como já estava. Especialidade com nome novo é criada.
     Esforço: baixo, medio ou alto. Modelo ou esforço vazio usa o geral. -->
<emma>
  <personalidade>{}</personalidade>
  <geral modelo=\"{}\" esforco=\"{}\"/>
  <especialidades>
",
        esc(&text("personality")), model(&text("model_id")), effort(&text("effort"))
    );
    for p in db.profiles()? {
        let m = p.model_id.as_deref().map(model).unwrap_or_default();
        x.push_str(&format!("    <especialidade nome=\"{}\" modelo=\"{m}\" esforco=\"{}\">{}</especialidade>\n", esc(&p.name), effort(&p.effort), esc(&p.persona)));
    }
    let v = voice::state(e)?;
    let get = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let service = |k: &str| providers.iter().find(|p| p.id == get(k)).map(|p| esc(&p.name)).unwrap_or_default();
    x.push_str(&format!(
        "  </especialidades>\n  <voz fala=\"{}\" voz=\"{}\" modelo_fala=\"{}\" ouve=\"{}\" modelo_ouve=\"{}\"/>\n  <limites gasto=\"{}\" espera=\"{}\"/>\n",
        service("provider_id"), esc(&get("voice")), esc(&get("speak")), service("hear_id"), esc(&get("hear")), db.task_limit(), db.idle_secs()
    ));
    x.push_str("  <!-- As chaves não saem do app. Num aparelho novo, troque cada COLE_SUA_CHAVE_AQUI pela sua. -->\n  <provedores>\n");
    for p in &providers {
        let place = match keys::service_of(p) {
            (Some(s), true) => format!("servico=\"{s}\""),
            (Some(s), false) => format!("servico=\"{s}\" endereco=\"{}\"", esc(&p.base_url)),
            (None, _) => format!("endereco=\"{}\"", esc(&p.base_url)),
        };
        x.push_str(&format!("    <provedor nome=\"{}\" {place} chave=\"COLE_SUA_CHAVE_AQUI\">\n", esc(&p.name)));
        for m in models.iter().filter(|m| m.provider_id == p.id) {
            x.push_str(&format!("      <modelo>{}; {}; {}</modelo>\n", esc(&m.name), m.price_in, m.price_out));
        }
        x.push_str("    </provedor>\n");
    }
    x.push_str("  </provedores>\n</emma>\n");
    Ok(x)
}

/// Aplica o arquivo. Devolve o que mudou e o que ficou faltando. O que o arquivo não cita fica como está.
pub fn import(e: &Arc<Engine>, text: &str) -> Result<Value> {
    let text = text.trim_start_matches('\u{feff}').trim();
    let doc = roxmltree::Document::parse(text)
        .map_err(|e| Error(format!("O XML tem um erro perto da linha {}. Confira se todas as etiquetas abrem e fecham.", e.pos().row)))?;
    let root = doc.root_element();
    if root.tag_name().name() != "emma" {
        return err("Este XML não é uma configuração da Emma: a primeira etiqueta precisa ser <emma>.");
    }
    let find = |tag: &str| root.children().find(|n| n.tag_name().name() == tag);
    let body = |n: roxmltree::Node| n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>().trim().to_string();
    let effort = |n: roxmltree::Node| -> Result<Option<String>> {
        let Some(v) = n.attribute("esforco") else { return Ok(None) };
        let v = v.trim().to_lowercase().replace('é', "e");
        if v.is_empty() {
            return Ok(Some(v));
        }
        EFFORTS.iter().find(|x| x.0 == v || x.1 == v).map(|x| Some(x.0.to_string())).ok_or(Error(format!("Esforço \"{v}\" não existe. Use baixo, medio ou alto.")))
    };

    // Confere o arquivo inteiro antes de mudar qualquer coisa.
    let mut skills = vec![];
    for n in find("especialidades").into_iter().flat_map(|n| n.children().filter(|c| c.tag_name().name() == "especialidade")) {
        let name = n.attribute("nome").unwrap_or("").trim().to_string();
        if name.is_empty() {
            return err("Uma especialidade do arquivo está sem o nome.");
        }
        if skills.iter().any(|(o, ..): &(String, String, Option<String>, Option<String>)| same(o, &name)) {
            return err(format!("A especialidade {name} aparece duas vezes no arquivo."));
        }
        skills.push((name, body(n), n.attribute("modelo").map(|m| m.trim().to_string()), effort(n)?));
    }
    let base_effort = find("geral").map(effort).transpose()?.flatten();
    let limits = match find("limites") {
        Some(n) => {
            let num = |k: &str, old: f64| n.attribute(k).map_or(Some(old), |v| v.trim().replace(',', ".").parse::<f64>().ok());
            let (l, i) = (num("gasto", e.db.task_limit()), num("espera", e.db.idle_secs() as f64));
            match (l.filter(|v| (0.01..=1000.0).contains(v)), i.filter(|v| (10.0..=900.0).contains(v))) {
                (Some(l), Some(i)) => Some((l, i as u64)),
                _ => return err("Nos limites do arquivo, use gasto entre 0,01 e 1000 e espera entre 10 e 900."),
            }
        }
        None => None,
    };

    let (mut done, mut missing) = (vec![], vec![]);
    let db = &e.db;
    if let Some(n) = find("provedores") {
        let (saved, bare) = keys::import_filled(e, &text[n.range()])?;
        if !saved.is_empty() {
            done.push(format!("provedores ({})", saved.join(", ")));
        }
        missing.extend(bare.into_iter().map(|n| format!("a chave de {n}")));
    }
    let models = db.models()?;
    let mut model = |name: &str| -> Result<Option<String>> {
        let hits: Vec<_> = models.iter().filter(|m| same(&m.name, name)).collect();
        // O mesmo modelo pode estar em dois provedores: vale o que tem chave.
        let mut best = hits.first().map(|m| m.id.clone());
        for m in &hits {
            if e.secrets.get(&m.provider_id)?.is_some() {
                best = Some(m.id.clone());
                break;
            }
        }
        if best.is_none() && !name.is_empty() {
            let miss = format!("o modelo {name}");
            if !missing.contains(&miss) {
                missing.push(miss);
            }
        }
        Ok(best)
    };
    let old = state(db)?;
    let was = |k: &str| old[k].as_str().unwrap_or("").to_string();
    let person = find("personalidade").map(body);
    let base_model = match find("geral").and_then(|n| n.attribute("modelo")).map(str::trim) {
        Some("") => Some(String::new()),
        Some(m) => model(m)?,
        None => None,
    };
    if person.is_some() {
        done.push("personalidade".into());
    }
    if base_model.is_some() || base_effort.is_some() {
        done.push("modelo e esforço gerais".into());
    }
    save(db, &person.unwrap_or(was("personality")), &base_model.unwrap_or(was("model_id")), &base_effort.unwrap_or(was("effort")))?;

    if !skills.is_empty() {
        done.push(format!("especialidades ({})", skills.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", ")));
    }
    for (name, persona, m, effort) in skills {
        let mut p = db.profiles()?.into_iter().find(|p| same(&p.name, &name)).unwrap_or(Profile {
            id: String::new(), key: String::new(), name: name.clone(), persona: String::new(), model_id: None, effort: String::new(),
        });
        p.persona = persona;
        match m.as_deref() {
            Some("") => p.model_id = None,
            Some(m) => p.model_id = model(m)?.or(p.model_id),
            None => {}
        }
        p.effort = effort.unwrap_or(p.effort);
        save_skill(db, p)?;
    }
    if let Some(n) = find("voz") {
        let mut v = voice::state(e)?;
        let providers = db.providers()?;
        for (attr, key) in [("voz", "voice"), ("modelo_fala", "speak"), ("modelo_ouve", "hear")] {
            if let Some(a) = n.attribute(attr) {
                v[key] = json!(a);
            }
        }
        for (attr, key) in [("fala", "provider_id"), ("ouve", "hear_id")] {
            match n.attribute(attr).map(str::trim) {
                None => {}
                Some("") => v[key] = json!(""),
                Some(a) => match providers.iter().find(|p| same(&p.name, a)) {
                    Some(p) => v[key] = json!(p.id),
                    None => missing.push(format!("o serviço de voz {a}")),
                },
            }
        }
        voice::save(e, &v)?;
        done.push("voz".into());
    }
    if let Some((l, i)) = limits {
        db.set_setting("task_limit_usd", &l.to_string())?;
        db.set_setting("idle_secs", &i.to_string())?;
        done.push("limites".into());
    }
    if done.is_empty() {
        return err("O arquivo não tem nada para configurar.");
    }
    Ok(json!({"done": done, "missing": missing}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separa_o_comeco_igual() {
        let t = |a: &[&str]| common_start(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(t(&["Sou a Emma. Falo assim! Aqui escrevo.", "Sou a Emma. Falo assim! Aqui programo."]), "Sou a Emma. Falo assim!");
        assert_eq!(t(&["Igual em tudo", "Igual em tudo"]), "Igual em tudo");
        assert_eq!(t(&["Olá", "Tchau"]), "");
        assert_eq!(t(&["Você é boa. Ação", "Você é boa. Avó"]), "Você é boa.");
    }
}
