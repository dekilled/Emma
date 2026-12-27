//! Ferramentas da Emma. São as mesmas em todos os perfis: nenhum perfil fica sem poder agir.

use crate::db::{new_id, Db};
use crate::model::*;
use crate::{err, files, keys, mirror, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

const READ_CHARS: usize = 60_000;

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

/// Na conversa ela lê, anota e dispara trabalhos; quem grava arquivos é o trabalho em segundo plano.
pub fn defs(front: bool) -> Vec<ToolDef> {
    let mut all = base_defs();
    if !front {
        return all;
    }
    all.retain(|t| !is_write(t.name));
    let s = |d: &str| json!({"type": "string", "description": d});
    let say = s("O que ele lê agora no chat, no seu jeito de falar, em uma a três frases: reaja ao que ele disse, conte como entendeu e o que começou. Não diga que já está pronto");
    all.push(ToolDef {
        name: "start_work",
        description: "Começa um trabalho em segundo plano e libera a conversa na hora. É a única forma de criar ou mudar arquivos. O trabalho enxerga esta conversa, a memória, as fichas e os arquivos, e avisa no chat quando terminar.",
        schema: json!({"type": "object", "properties": {
            "say": say,
            "title": s("Nome curto do trabalho, por exemplo: Escrever o capítulo 2"),
            "brief": s("O pedido completo, com tudo que ele quer, o que foi combinado e o resultado esperado")
        }, "required": ["say", "title", "brief"], "additionalProperties": false}),
    });
    all.push(ToolDef {
        name: "adjust_work",
        description: "Manda um recado para um trabalho em segundo plano que ainda está rodando, quando ele muda ou completa o pedido.",
        schema: json!({"type": "object", "properties": {
            "say": s("O que ele lê agora no chat, em uma ou duas frases"),
            "work": s("Código do trabalho, como aparece no contexto"),
            "note": s("O que muda")
        }, "required": ["say", "work", "note"], "additionalProperties": false}),
    });
    all
}

fn base_defs() -> Vec<ToolDef> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let list = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    let obj = |props: Value, req: Value| json!({"type": "object", "properties": props, "required": req, "additionalProperties": false});
    vec![
        ToolDef {
            name: "list_files",
            description: "Lista os arquivos do projeto com o tamanho de cada um.",
            schema: obj(json!({}), json!([])),
        },
        ToolDef {
            name: "read_file",
            description: "Lê um arquivo de texto do projeto. Leia antes de continuar, revisar ou depender de um arquivo que não esteja no contexto.",
            schema: obj(json!({"path": s("Caminho relativo à pasta do projeto"), "offset": {"type": "integer", "description": "Caractere inicial, para continuar um arquivo longo"}}), json!(["path"])),
        },
        ToolDef {
            name: "write_file",
            description: "Grava um arquivo no projeto. É a única forma de um arquivo existir: texto escrito no chat não é salvo. Mande o conteúdo completo e desenvolvido, nunca um resumo no lugar dele. Para textos muito longos, crie o arquivo e continue com mode \"append\".",
            schema: obj(json!({
                "path": s("Caminho relativo, com pastas se fizer sentido, por exemplo capitulos/01.md"),
                "content": s("Conteúdo completo"),
                "mode": {"type": "string", "enum": ["write", "append"], "description": "write cria ou substitui; append acrescenta no fim. Padrão: write"},
                "base": {"type": "boolean", "description": "true se for um arquivo que guia os outros (bíblia da história, regras, planejamento, arquitetura). Ele passa a acompanhar todas as tarefas."}
            }), json!(["path", "content"])),
        },
        ToolDef {
            name: "edit_file",
            description: "Troca um trecho exato de um arquivo existente. O trecho precisa aparecer uma única vez.",
            schema: obj(json!({"path": s("Caminho relativo"), "old_text": s("Trecho exato atual"), "new_text": s("Trecho novo")}), json!(["path", "old_text", "new_text"])),
        },
        ToolDef {
            name: "update_memory",
            description: "Atualiza a memória do projeto: é o que permite saber onde paramos depois de fechar o app. Chame sempre que o trabalho avançar ou um combinado mudar. Mande só os campos que mudaram.",
            schema: obj(json!({
                "status": s("Situação atual do projeto, em poucas frases"),
                "where_stopped": s("Onde paramos exatamente e qual é o próximo passo"),
                "work_instructions": s("Combinados permanentes de como trabalhar neste projeto. Substitui o texto atual inteiro"),
                "done": list("Itens concluídos agora. Se o item já estava pendente, repita o texto igual"),
                "pending": list("Itens novos que ainda faltam")
            }), json!([])),
        },
        ToolDef {
            name: "save_records",
            description: "Cria ou atualiza fichas na base de dados do projeto: personagens, lugares, objetos, regras do mundo, linha do tempo, decisões técnicas. Uma ficha com a mesma história, tipo e nome é substituída, então mande o conteúdo inteiro.",
            schema: obj(json!({"records": {"type": "array", "items": obj(json!({
                "story": s("Nome da história a que a ficha pertence, escrito igual nas outras fichas dela. Texto vazio só quando vale para o projeto inteiro"),
                "kind": s("Tipo, por exemplo personagem, lugar, regra, evento, decisao"),
                "name": s("Nome"),
                "content": s("Conteúdo completo da ficha")
            }), json!(["story", "kind", "name", "content"]))}}), json!(["records"])),
        },
        ToolDef {
            name: "read_records",
            description: "Lê fichas inteiras da base de dados pelo nome, tipo ou história.",
            schema: obj(json!({"query": s("Parte do nome, do tipo ou da história")}), json!(["query"])),
        },
    ]
}

pub fn is_write(tool: &str) -> bool {
    matches!(tool, "write_file" | "edit_file")
}
pub fn changes_something(tool: &str) -> bool {
    is_write(tool) || matches!(tool, "update_memory" | "save_records")
}

pub fn changed(actions: &[Action]) -> bool {
    actions.iter().any(|a| a.ok && changes_something(&a.tool))
}

pub struct Env<'a> {
    pub db: &'a Db,
    pub project_id: &'a str,
    pub root: &'a Path,
    /// Arquivos-base que não couberam no contexto e ainda não foram lidos nesta tarefa.
    pub unread_base: &'a mut BTreeSet<String>,
}

pub struct Outcome {
    pub target: String,
    pub detail: String,
    /// Texto devolvido ao modelo.
    pub content: String,
}

fn parse<T: for<'de> Deserialize<'de>>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| crate::Error(format!("Parâmetros inválidos: {e}")))
}

pub fn target_of(input: &Value) -> String {
    input.get("path").or_else(|| input.get("query")).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn run(env: &mut Env, call: &Call) -> Result<Outcome> {
    match call.name.as_str() {
        "list_files" => {
            let mut l = files::list(env.root)?;
            l.retain(|f| !mirror::is_mirror(&f.path));
            let text = if l.is_empty() {
                "A pasta do projeto está vazia.".into()
            } else {
                l.iter().map(|f| format!("{} ({} bytes)", f.path, f.size)).collect::<Vec<_>>().join("\n")
            };
            Ok(Outcome { target: String::new(), detail: format!("{} arquivos", l.len()), content: text })
        }
        "read_file" => {
            #[derive(Deserialize)]
            struct In {
                path: String,
                #[serde(default)]
                offset: usize,
            }
            let i: In = parse(&call.input)?;
            let text = files::read_text(env.root, &i.path)?;
            if keys::holds_key(&text) {
                env.unread_base.remove(&norm(&i.path));
                return err("Este arquivo guarda chaves de API, então o app não mostra o conteúdo. Avise que ele deve ficar fora da pasta do projeto.");
            }
            let total = text.chars().count();
            let part: String = text.chars().skip(i.offset).take(READ_CHARS).collect();
            let end = i.offset + part.chars().count();
            let mut content = part;
            if end < total {
                content.push_str(&format!("\n\n[Mostrados os caracteres {} a {end} de {total}. Continue com offset {end}.]", i.offset));
            } else {
                env.unread_base.remove(&norm(&i.path));
            }
            Ok(Outcome { target: i.path, detail: format!("{total} caracteres"), content })
        }
        "write_file" => {
            #[derive(Deserialize)]
            struct In {
                path: String,
                content: String,
                #[serde(default)]
                mode: Option<String>,
                #[serde(default)]
                base: Option<bool>,
            }
            let i: In = parse(&call.input)?;
            not_mirror(&i.path)?;
            must_read_base(env, &i.path)?;
            if i.content.trim().is_empty() {
                return err("O conteúdo veio vazio. Nada foi gravado.");
            }
            let append = i.mode.as_deref() == Some("append");
            let existed = files::resolve(env.root, &i.path)?.is_file();
            let full = if append && existed {
                let mut old = files::read_text(env.root, &i.path)?;
                old.push_str(&i.content);
                old
            } else {
                i.content
            };
            let n = files::write_bytes(env.root, &i.path, full.as_bytes())?;
            if let Some(b) = i.base {
                env.db.set_base_file(env.project_id, &norm(&i.path), b)?;
            }
            let words = full.split_whitespace().count();
            let what = match (existed, append) {
                (true, true) => "Acrescentado",
                (true, false) => "Substituído",
                _ => "Criado",
            };
            let detail = format!("{what}: {words} palavras, {n} bytes, conferido no disco");
            Ok(Outcome { content: format!("{}: {detail}", i.path), target: i.path, detail })
        }
        "edit_file" => {
            #[derive(Deserialize)]
            struct In {
                path: String,
                old_text: String,
                new_text: String,
            }
            let i: In = parse(&call.input)?;
            not_mirror(&i.path)?;
            must_read_base(env, &i.path)?;
            let text = files::read_text(env.root, &i.path)?;
            let hits = if i.old_text.is_empty() { 0 } else { text.matches(&i.old_text).count() };
            if hits != 1 {
                return err(format!("O trecho aparece {hits} vezes em \"{}\". Precisa aparecer exatamente uma. Nada foi alterado.", i.path));
            }
            let n = files::write_bytes(env.root, &i.path, text.replacen(&i.old_text, &i.new_text, 1).as_bytes())?;
            let detail = format!("Editado: {n} bytes, conferido no disco");
            Ok(Outcome { content: format!("{}: {detail}", i.path), target: i.path, detail })
        }
        "update_memory" => {
            #[derive(Deserialize)]
            struct In {
                status: Option<String>,
                where_stopped: Option<String>,
                work_instructions: Option<String>,
                #[serde(default)]
                done: Vec<String>,
                #[serde(default)]
                pending: Vec<String>,
            }
            let i: In = parse(&call.input)?;
            let mut parts = vec![];
            let mut m = env.db.memory(env.project_id)?;
            let mut touched = false;
            for (name, new, slot) in [
                ("status", i.status, &mut m.status),
                ("onde paramos", i.where_stopped, &mut m.where_stopped),
                ("instruções de trabalho", i.work_instructions, &mut m.work_instructions),
            ] {
                if let Some(v) = new.filter(|v| !v.trim().is_empty()) {
                    *slot = v;
                    parts.push(name.to_string());
                    touched = true;
                }
            }
            if touched {
                env.db.save_memory(env.project_id, &m)?;
            }
            let items = env.db.memory_items(env.project_id)?;
            for (list, done) in [(&i.done, true), (&i.pending, false)] {
                for text in list.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
                    let id = items.iter().find(|x| x.text.eq_ignore_ascii_case(text)).map(|x| x.id.clone());
                    env.db.save_memory_item(&MemoryItem {
                        id: id.unwrap_or_else(new_id),
                        project_id: env.project_id.into(),
                        text: text.into(),
                        done,
                    })?;
                }
            }
            if !i.done.is_empty() {
                parts.push(format!("{} feito(s)", i.done.len()));
            }
            if !i.pending.is_empty() {
                parts.push(format!("{} pendente(s)", i.pending.len()));
            }
            if parts.is_empty() {
                return err("Nenhum campo foi enviado. A memória não mudou.");
            }
            let detail = parts.join(", ");
            Ok(Outcome { target: "Memória".into(), content: format!("Memória atualizada: {detail}"), detail })
        }
        "save_records" => {
            #[derive(Deserialize)]
            struct R {
                #[serde(default)]
                story: String,
                kind: String,
                name: String,
                content: String,
            }
            #[derive(Deserialize)]
            struct In {
                records: Vec<R>,
            }
            let i: In = parse(&call.input)?;
            if i.records.is_empty() || i.records.iter().any(|r| r.name.trim().is_empty() || r.content.trim().is_empty()) {
                return err("Toda ficha precisa de nome e conteúdo. Nada foi gravado.");
            }
            let old = env.db.records(env.project_id)?;
            let mut names = vec![];
            for r in i.records {
                let id = old
                    .iter()
                    .find(|o| o.story.to_lowercase() == r.story.trim().to_lowercase() && o.kind.to_lowercase() == r.kind.to_lowercase() && o.name.to_lowercase() == r.name.to_lowercase())
                    .map(|o| o.id.clone())
                    .unwrap_or_else(new_id);
                names.push(r.name.clone());
                env.db.save_record(&Record { id, project_id: env.project_id.into(), story: r.story.trim().into(), kind: r.kind, name: r.name, content: r.content })?;
            }
            let detail = names.join(", ");
            Ok(Outcome { target: "Fichas".into(), content: format!("Fichas gravadas: {detail}"), detail })
        }
        "read_records" => {
            #[derive(Deserialize)]
            struct In {
                query: String,
            }
            let i: In = parse(&call.input)?;
            let q = i.query.to_lowercase();
            let hits: Vec<_> = env
                .db
                .records(env.project_id)?
                .into_iter()
                .filter(|r| r.name.to_lowercase().contains(&q) || r.kind.to_lowercase().contains(&q) || r.story.to_lowercase().contains(&q))
                .collect();
            let content = if hits.is_empty() {
                "Nenhuma ficha encontrada.".into()
            } else {
                hits.iter().map(|r| format!("## {} ({}{})\n{}", r.name, r.kind, if r.story.is_empty() { String::new() } else { format!(", história: {}", r.story) }, r.content)).collect::<Vec<_>>().join("\n\n")
            };
            Ok(Outcome { target: i.query, detail: format!("{} fichas", hits.len()), content })
        }
        other => err(format!("Ferramenta desconhecida: {other}")),
    }
}

pub fn norm(path: &str) -> String {
    path.trim().replace('\\', "/").trim_start_matches("./").to_string()
}

fn not_mirror(path: &str) -> Result<()> {
    if mirror::is_mirror(path) {
        return err("Este arquivo é escrito pelo app a partir do banco. Use save_records para as fichas e update_memory para a memória. Nada foi gravado.");
    }
    Ok(())
}

/// Emma antiga escrevia sem olhar os arquivos que guiam o projeto. Aqui o app não deixa.
fn must_read_base(env: &Env, path: &str) -> Result<()> {
    let missing: Vec<_> = env.unread_base.iter().filter(|p| **p != norm(path)).cloned().collect();
    if missing.is_empty() {
        return Ok(());
    }
    err(format!("Antes de escrever, leia até o fim os arquivos-base que ainda não estão no contexto: {}. Nada foi gravado.", missing.join(", ")))
}
