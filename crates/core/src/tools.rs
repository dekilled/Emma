//! Ferramentas da Emma. São as mesmas em todos os perfis: nenhum perfil fica sem poder agir.

use crate::db::{new_id, Db};
use crate::model::*;
use crate::{err, files, keys, media, memory, mirror, plugins, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

const READ_CHARS: usize = 60_000;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// Na conversa ela lê, anota e dispara trabalhos; quem grava arquivos é o trabalho em segundo plano.
/// `skills` são as especialidades que ela pode dar a um trabalho quando a escolha é automática.
pub fn defs(front: bool, area: &str, closed: bool, skills: &[String], installed: &[plugins::Plugin]) -> Vec<ToolDef> {
    let mut all = base_defs();
    all.extend(plugin_defs(installed));
    // De workspace fechado e do Code nada vai para a memória geral.
    all.retain(|t| (t.name != "remember" || !(closed || area == "code")) && (t.name != "look_workspace" || area == "chat"));
    if !front {
        return all;
    }
    all.retain(|t| !is_write(&t.name));
    let s = |d: &str| json!({"type": "string", "description": d});
    let say = s("O que ele lê agora no chat, no seu jeito de falar, em uma a três frases: reaja ao que ele disse, conte como entendeu e o que começou. Não diga que já está pronto");
    all.push(ToolDef {
        name: "start_work".into(),
        description: "Começa um trabalho em segundo plano e libera a conversa na hora. É a única forma de criar ou mudar arquivos. O trabalho enxerga esta conversa, a memória, as fichas e os arquivos, e avisa no chat quando terminar.".into(),
        schema: json!({"type": "object", "properties": {
            "say": say,
            "title": s("Nome curto do trabalho, por exemplo: Escrever o capítulo 2"),
            "brief": s("O pedido completo, com tudo que ele quer, o que foi combinado e o resultado esperado"),
            "expected_files": {"type": "array", "items": {"type": "string"}, "description": "Arquivos relativos que este trabalho precisa criar ou atualizar para estar pronto, quando já der para saber. Exemplo: historia/capitulo-01.md, historia/biblia-do-mundo.md, historia/status-do-projeto.md. O app confere cada um no disco antes de aceitar o aviso de pronto"}
        }, "required": ["say", "title", "brief"], "additionalProperties": false}),
    });
    if let (false, Some(start)) = (skills.is_empty(), all.last_mut()) {
        start.schema["properties"]["specialty"] = json!({"type": "string", "enum": skills, "description": "Especialidade que combina com este trabalho. Escolha você, pelo que ele é"});
    }
    all.push(ToolDef {
        name: "adjust_work".into(),
        description: "Manda um recado para um trabalho em segundo plano que ainda está rodando, quando ele muda ou completa o pedido.".into(),
        schema: json!({"type": "object", "properties": {
            "say": s("O que ele lê agora no chat, em uma ou duas frases"),
            "work": s("Código do trabalho, como aparece no contexto"),
            "note": s("O que muda")
        }, "required": ["say", "work", "note"], "additionalProperties": false}),
    });
    if area == "chat" {
        all.push(ToolDef {
            name: "send_to_code".into(),
            description: "Manda um prompt para um workspace e o trabalho começa lá, numa conversa nova: no Code se o workspace é do Code, em Projetos se é de Projetos. Só quando ele pedir ou concordar.".into(),
            schema: json!({"type": "object", "properties": {
                "say": s("O que ele lê agora no chat: o que você mandou e para onde, em uma a três frases"),
                "workspace": s("Nome do workspace, como aparece no contexto"),
                "prompt": s("O pedido completo, com contexto, objetivo, arquivos envolvidos, limites e como saber que ficou pronto. Quem recebe não vê esta conversa"),
                "code": {"type": "boolean", "description": "true só quando ele disser que é para ir ao Code: um workspace de Projetos passa a ser do Code"}
            }, "required": ["say", "workspace", "prompt"], "additionalProperties": false}),
        });
        all.push(ToolDef {
            name: "make_workspace".into(),
            description: "Transforma esta conversa em um workspace próprio, com tudo que já tem: arquivos, memória, fichas e a própria conversa. A tela dele muda para lá sozinha. Chame assim que ele pedir ou topar.".into(),
            schema: json!({"type": "object", "properties": {
                "say": s("O que ele lê agora no chat, em uma a três frases"),
                "name": s("Nome curto do workspace, tirado da ideia ou escolhido por ele"),
                "instructions": s("A ideia e os combinados que valem para o workspace inteiro, completos. Entram em todas as conversas dele"),
                "code": {"type": "boolean", "description": "true só quando ele disser que é para ser um projeto do Code. Sem isso, nasce em Projetos"}
            }, "required": ["say", "name", "instructions"], "additionalProperties": false}),
        });
    }
    for (name, description) in [
        ("pause_work", "Pausa um trabalho rodando ou tira um da fila, quando ele pede para pausar ou segurar. O que já foi gravado fica, e dá para retomar."),
        ("resume_work", "Retoma um trabalho pausado, interrompido ou que falhou, do ponto em que parou."),
    ] {
        all.push(ToolDef {
            name: name.into(),
            description: description.into(),
            schema: json!({"type": "object", "properties": {
                "say": s("O que ele lê agora no chat, em uma ou duas frases"),
                "work": s("Código do trabalho, como aparece no contexto")
            }, "required": ["say", "work"], "additionalProperties": false}),
        });
    }
    all
}

/// Ferramentas que só existem na conversa: elas mandam nos trabalhos.
pub fn manages(tool: &str) -> bool {
    matches!(tool, "start_work" | "adjust_work" | "pause_work" | "resume_work" | "send_to_code" | "make_workspace")
}

fn base_defs() -> Vec<ToolDef> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let list = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    let obj = |props: Value, req: Value| json!({"type": "object", "properties": props, "required": req, "additionalProperties": false});
    vec![
        ToolDef {
            name: "list_files".into(),
            description: "Lista os arquivos do projeto com o tamanho de cada um.".into(),
            schema: obj(json!({}), json!([])),
        },
        ToolDef {
            name: "read_file".into(),
            description: "Lê um arquivo de texto do projeto, ou mostra uma imagem ou um PDF. Leia antes de continuar, revisar ou depender de um arquivo que não esteja no contexto.".into(),
            schema: obj(json!({"path": s("Caminho relativo à pasta do projeto"), "offset": {"type": "integer", "description": "Caractere inicial, para continuar um arquivo longo"}}), json!(["path"])),
        },
        ToolDef {
            name: "write_file".into(),
            description: "Grava um arquivo no projeto. É a única forma de um arquivo existir: texto escrito no chat não é salvo. Mande o conteúdo completo e desenvolvido, nunca um resumo no lugar dele. Para textos muito longos, crie o arquivo e continue com mode \"append\".".into(),
            schema: obj(json!({
                "path": s("Caminho relativo, com pastas se fizer sentido, por exemplo capitulos/01.md"),
                "content": s("Conteúdo completo"),
                "mode": {"type": "string", "enum": ["write", "append"], "description": "write cria ou substitui; append acrescenta no fim. Padrão: write"},
                "base": {"type": "boolean", "description": "true se for um arquivo que guia os outros (bíblia da história, regras, planejamento, arquitetura). Ele passa a acompanhar todas as tarefas."}
            }), json!(["path", "content"])),
        },
        ToolDef {
            name: "edit_file".into(),
            description: "Troca um trecho exato de um arquivo existente. O trecho precisa aparecer uma única vez.".into(),
            schema: obj(json!({"path": s("Caminho relativo"), "old_text": s("Trecho exato atual"), "new_text": s("Trecho novo")}), json!(["path", "old_text", "new_text"])),
        },
        ToolDef {
            name: "copy_file".into(),
            description: "Copia um arquivo do projeto para outro lugar dele, sem abrir. Serve para levar um anexo, como uma imagem, para dentro da pasta do app.".into(),
            schema: obj(json!({"from": s("Caminho relativo atual"), "to": s("Caminho relativo da cópia, com nome e extensão")}), json!(["from", "to"])),
        },
        ToolDef {
            name: "update_memory".into(),
            description: "Atualiza a memória do projeto: é o que permite saber onde paramos depois de fechar o app. Chame sempre que o trabalho avançar ou um combinado mudar. Mande só os campos que mudaram.".into(),
            schema: obj(json!({
                "status": s("Situação atual do projeto, em poucas frases"),
                "where_stopped": s("Onde paramos exatamente e qual é o próximo passo"),
                "work_instructions": s("Combinados permanentes de como trabalhar neste projeto. Substitui o texto atual inteiro"),
                "done": list("Itens concluídos agora. Se o item já estava pendente, repita o texto igual"),
                "pending": list("Itens novos que ainda faltam")
            }), json!([])),
        },
        ToolDef {
            name: "save_records".into(),
            description: "Cria ou atualiza fichas na base de dados do projeto: personagens, lugares, objetos, regras do mundo, linha do tempo, decisões técnicas. Uma ficha com a mesma história, tipo e nome é substituída, então mande o conteúdo inteiro.".into(),
            schema: obj(json!({"records": {"type": "array", "items": obj(json!({
                "story": s("Nome da história a que a ficha pertence, escrito igual nas outras fichas dela. Texto vazio só quando vale para o projeto inteiro"),
                "kind": s("Tipo, por exemplo personagem, lugar, regra, evento, decisao"),
                "name": s("Nome"),
                "content": s("Conteúdo completo da ficha")
            }), json!(["story", "kind", "name", "content"]))}}), json!(["records"])),
        },
        ToolDef {
            name: "read_records".into(),
            description: "Lê fichas inteiras da base de dados pelo nome, tipo ou história.".into(),
            schema: obj(json!({"query": s("Parte do nome, do tipo ou da história")}), json!(["query"])),
        },
        ToolDef {
            name: "search_memory".into(),
            description: "Procura em todas as conversas, memórias e fichas dos outros workspaces. Use quando ele citar algo que não está no contexto, antes de dizer que não lembra.".into(),
            schema: obj(json!({"query": s("Palavras-chave")}), json!(["query"])),
        },
        ToolDef {
            name: "remember".into(),
            description: "Guarda na memória geral, que vale em todas as conversas, ou esquece algo de lá.".into(),
            schema: obj(json!({"add": list("Fatos curtos e completos, um por item"), "forget": list("Itens a esquecer, com o texto igual ao guardado")}), json!([])),
        },
        ToolDef {
            name: "look_workspace".into(),
            description: "Analisa um workspace sem mudar nada: sem path, mostra memória, fichas e lista de arquivos; com path, lê o arquivo.".into(),
            schema: obj(json!({"workspace": s("Nome do workspace"), "path": s("Arquivo a ler, relativo ao workspace"), "offset": {"type": "integer", "description": "Caractere inicial, para continuar um arquivo longo"}}), json!(["workspace"])),
        },
    ]
}

pub fn is_write(tool: &str) -> bool {
    matches!(tool, "write_file" | "edit_file" | "copy_file")
}
pub fn changes_something(tool: &str) -> bool {
    is_write(tool)
        || matches!(tool, "update_memory" | "save_records" | "remember" | "plugin_create" | "plugin_update" | "plugin_delete" | "plugin_set_enabled" | "plugin_call")
        || (tool.starts_with("plugin_") && !matches!(tool, "plugin_list" | "plugin_read"))
}

pub fn changed(actions: &[Action]) -> bool {
    actions.iter().any(|a| a.ok && changes_something(&a.tool))
}

pub struct Env<'a> {
    pub db: &'a Db,
    pub project_id: &'a str,
    pub conversation_id: &'a str,
    /// Memória em que esta área escreve.
    pub memory: &'a str,
    pub root: &'a Path,
    /// Pasta dos plug-ins instalados (dados do app, fora dos projetos).
    pub plugins: &'a Path,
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
    input.get("path").or_else(|| input.get("to")).or_else(|| input.get("query")).or_else(|| input.get("workspace")).or_else(|| input.get("id")).and_then(Value::as_str).unwrap_or("").to_string()
}


/// Plug-ins: gestão e as ferramentas declaradas pelos ativos, como plugin_<id>_<nome>.
/// Desativado não entra no catálogo. O recibo é a ação registrada, como nas outras.
fn plugin_defs(installed: &[plugins::Plugin]) -> Vec<ToolDef> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let obj = |props: Value, req: Value| json!({"type": "object", "properties": props, "required": req, "additionalProperties": false});
    let manifest = json!({"type": "object", "description": "Manifesto: id (slug), name, description, icon (emoji), version, permissions (storage/http/notify/voice/emma), settings [{key,label,kind,default}], tools [{name,description,input_schema,action:{kind: storage_get|storage_set|storage_append|storage_delete|http_get|notify, key?, url? com {{settings.x}}/{{input.x}}, title?, body?}}]. Cada ação exige a permissão correspondente declarada."});
    let mut all = vec![
        ToolDef { name: "plugin_list".into(), description: "Lista os plug-ins instalados, ativos ou não, com permissões e ferramentas.".into(), schema: obj(json!({}), json!([])) },
        ToolDef { name: "plugin_create".into(), description: "Cria um plug-in novo para ele: manifesto + HTML único da tela, com <style> e <script> embutidos. A tela abre cheia, transparente sobre o papel de parede, isolada: nada de fora carrega (biblioteca, CDN, fonte) e localStorage não existe. A ponte é window.Lumna, tudo assíncrono: storage.get(chave) devolve o valor ou null, storage.set(chave, valor), storage.list(), storage.delete(chave), settings(), http(url) devolve {status, body} com body em texto, notify(titulo, texto). Com a permissão voice: voice.listen({onLevel, silence}) abre o microfone do app, espera ele parar de falar e devolve o texto, ou \"\" se ele não disse nada; voice.stop() encerra a escuta já; voice.say(texto) fala com a sua voz e termina quando a fala acaba; voice.hush() cala e fecha o microfone; voice.status() devolve {hear, speak}. Com a permissão emma: emma.ask(texto, {speak, onText, about}) manda para você, na conversa própria do plug-in, e devolve a sua resposta; speak: true já vai falando enquanto você escreve e só devolve quando a fala termina, onText(textoAteAgora) mostra na tela, about explica o papel da conversa; emma.stop() interrompe. Chat ao vivo é um laço depois do toque em Começar: while (ativo) { const fala = await Lumna.voice.listen({onLevel}); if (!ativo) break; if (!fala) continue; mostrar(fala); await Lumna.emma.ask(fala, {speak: true, onText}); }, com botão para interromper (hush) e para encerrar, estado visível (ouvindo, pensando, falando), try/catch que mostra o erro e para o laço. Nunca peça para ele colar a sua resposta. A tela não usa SpeechRecognition, speechSynthesis nem getUserMedia. Peça só as permissões que a tela usa. Trate a falha de internet na própria tela. Uma ferramenta storage_append guarda o input inteiro como item da lista: a tela precisa ler o mesmo formato. Visual pelo tema: .screen por fora, .hero com .hero-icon, h1 e uma frase, conteúdo em .panel, listas em .rows, filtros em .chips, botão principal .primary, estado vazio em .empty, cores só das variáveis --bg, --card, --text, --dim, --accent, --line. Em três segundos ele precisa entender o que é e o que fazer, no celular. O app testa a tela tocando em cada botão e responde com o que deu errado: corrija com plugin_update até passar.".into(),
            schema: obj(json!({"manifest": manifest, "html": s("HTML completo da tela do plug-in, com <style> e <script> embutidos")}), json!(["manifest", "html"])) },
        ToolDef { name: "plugin_read".into(), description: "Lê o manifesto e o HTML de um plug-in, para revisar ou atualizar.".into(),
            schema: obj(json!({"id": s("Id do plug-in")}), json!(["id"])) },
        ToolDef { name: "plugin_update".into(), description: "Atualiza manifesto e/ou HTML de um plug-in existente. O id não muda; dados e configurações ficam. É assim que você corrige apontamentos de qualidade e falhas: mande a tela inteira de novo, já corrigida.".into(),
            schema: obj(json!({"id": s("Id do plug-in"), "manifest": manifest, "html": s("HTML novo completo")}), json!(["id"])) },
        ToolDef { name: "plugin_delete".into(), description: "Apaga um plug-in e os dados dele. Só quando ele pedir.".into(),
            schema: obj(json!({"id": s("Id do plug-in")}), json!(["id"])) },
        ToolDef { name: "plugin_set_enabled".into(), description: "Ativa ou desativa um plug-in. Desativado some da Central e das suas ferramentas.".into(),
            schema: obj(json!({"id": s("Id do plug-in"), "enabled": {"type": "boolean"}}), json!(["id", "enabled"])) },
        ToolDef { name: "plugin_call".into(), description: "Chama uma ferramenta declarada de um plug-in pelo id e nome. As dos plug-ins ativos também aparecem direto como plugin_<id>_<nome>; prefira essas.".into(),
            schema: obj(json!({"id": s("Id do plug-in"), "tool": s("Nome da ferramenta declarada"), "input": {"type": "object", "description": "Parâmetros da ferramenta"}}), json!(["id", "tool"])) },
    ];
    for p in installed.iter().filter(|p| p.enabled) {
        for t in &p.manifest.tools {
            let name = plugins::tool_id(&p.manifest.id, &t.name);
            // Plug-in instalado antes da conferência pode ter descrição quebrada: fica de fora daqui,
            // para não derrubar a conversa, e continua acessível por plugin_call.
            if name.len() > plugins::TOOL_NAME_MAX || plugins::schema_problem(&t.input_schema).is_some() {
                continue;
            }
            let schema = if t.input_schema.is_object() { t.input_schema.clone() } else { obj(json!({}), json!([])) };
            all.push(ToolDef {
                name,
                description: format!("[Plug-in {}] {}", p.manifest.name, t.description),
                schema,
            });
        }
    }
    all
}

fn plugin_outcome(target: String, detail: String, content: String) -> Result<Outcome> {
    Ok(Outcome { target, detail, content })
}

fn run_plugin(env: &Env, call: &Call) -> Option<Result<Outcome>> {
    let root = env.plugins;
    let id = call.input["id"].as_str().unwrap_or("").to_string();
    Some(match call.name.as_str() {
        "plugin_list" => plugins::list(root).map(|all| {
            let lines: Vec<String> = all.iter().map(|p| format!(
                "- {} ({}){}: {} | permissões: {} | ferramentas: {}",
                p.manifest.name, p.manifest.id, if p.enabled { "" } else { " [desativado]" },
                p.manifest.description,
                if p.manifest.permissions.is_empty() { "nenhuma".into() } else { p.manifest.permissions.join(", ") },
                p.manifest.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "),
            )).collect();
            Outcome { target: "Plug-ins".into(), detail: format!("{} instalados", all.len()),
                      content: if lines.is_empty() { "Nenhum plug-in instalado.".into() } else { lines.join("\n") } }
        }),
        "plugin_create" => (|| {
            let m: plugins::Manifest = parse(&call.input["manifest"])?;
            let html = call.input["html"].as_str().unwrap_or("");
            let p = plugins::create(root, &m, html)?;
            let notes = plugins::quality_notes(html);
            let review = if notes.is_empty() {
                "A tela segue a estrutura do tema.".to_string()
            } else {
                format!("Antes de responder, corrija estes apontamentos de qualidade com plugin_update, mandando a tela inteira de novo: {}.", notes.join("; "))
            };
            plugin_outcome(p.manifest.id.clone(),
                format!("Plug-in criado e conferido no disco: {} ({})", p.manifest.name, p.manifest.id),
                format!("Recibo: plug-in \"{}\" criado, ativo e visível na Central, manifesto e tela conferidos no disco. Permissões: {}. Ferramentas dele para você: {}. {review}",
                    p.manifest.name,
                    if p.manifest.permissions.is_empty() { "nenhuma".into() } else { p.manifest.permissions.join(", ") },
                    if p.manifest.tools.is_empty() { "nenhuma".into() } else { p.manifest.tools.iter().map(|t| format!("plugin_{}_{}", p.manifest.id, t.name)).collect::<Vec<_>>().join(", ") }))
        })(),
        "plugin_read" => (|| {
            let p = plugins::get(root, &id)?;
            let html = std::fs::read_to_string(root.join(&id).join("index.html"))?;
            plugin_outcome(id.clone(), format!("{} caracteres de HTML", html.chars().count()),
                format!("Manifesto:\n{}\n\nHTML:\n{}", serde_json::to_string_pretty(&p.manifest)?, html))
        })(),
        "plugin_update" => (|| {
            let m: Option<plugins::Manifest> = if call.input.get("manifest").is_some_and(|v| !v.is_null()) {
                Some(parse(&call.input["manifest"])?)
            } else { None };
            let p = plugins::update(root, &id, m.as_ref(), call.input["html"].as_str())?;
            let html_now = std::fs::read_to_string(root.join(&id).join("index.html")).unwrap_or_default();
            let notes = plugins::quality_notes(&html_now);
            let review = if notes.is_empty() {
                "A tela segue a estrutura do tema.".to_string()
            } else {
                format!("Ainda há apontamentos de qualidade para corrigir com outra atualização: {}.", notes.join("; "))
            };
            plugin_outcome(id.clone(), format!("Plug-in atualizado e conferido no disco: {}", p.manifest.name),
                format!("Recibo: plug-in \"{}\" atualizado e conferido no disco. {review}", p.manifest.name))
        })(),
        "plugin_delete" => plugins::delete(root, &id).map(|name| Outcome {
            target: id.clone(), detail: format!("Plug-in apagado: {name}"),
            content: format!("Plug-in \"{name}\" e os dados dele foram apagados."),
        }),
        "plugin_set_enabled" => (|| {
            let on = call.input["enabled"].as_bool().unwrap_or(true);
            let p = plugins::set_enabled(root, &id, on)?;
            plugin_outcome(id.clone(), format!("{} {}", p.manifest.name, if on { "ativado" } else { "desativado" }),
                format!("Plug-in \"{}\" {}.", p.manifest.name, if on { "ativado" } else { "desativado" }))
        })(),
        "plugin_call" => (|| {
            let tool = call.input["tool"].as_str().unwrap_or("");
            let input = call.input.get("input").cloned().unwrap_or_else(|| json!({}));
            let out = plugins::call_tool(root, &id, tool, &input)?;
            plugin_outcome(format!("{id}/{tool}"), "ferramenta do plug-in executada".into(),
                serde_json::to_string_pretty(&out)?)
        })(),
        other if other.starts_with("plugin_") => (|| {
            // plugin_<id>_<ferramenta>: o id pode ter hífen, a ferramenta underline.
            let all = plugins::list(root)?;
            let found = all.iter().find_map(|p| {
                other.strip_prefix(&format!("plugin_{}_", p.manifest.id))
                    .map(|tool| (p.manifest.id.clone(), tool.to_string()))
            });
            let Some((pid, tool)) = found else { return err(format!("Ferramenta desconhecida: {other}")) };
            let out = plugins::call_tool(root, &pid, &tool, &call.input)?;
            plugin_outcome(format!("{pid}/{tool}"), "ferramenta do plug-in executada".into(),
                serde_json::to_string_pretty(&out)?)
        })(),
        _ => return None,
    })
}

/// Falha de plug-in volta como instrução de correção, não só como contagem de falha:
/// o que aconteceu, que nada foi gravado e como tentar de novo.
fn plugin_error_hint(tool: &str, error: &str) -> String {
    let fix = if error.contains("Já existe um plug-in") {
        "Se é o mesmo plug-in, atualize ele com plugin_update em vez de criar outro; se é um novo de verdade, escolha outro id."
    } else if error.contains("permissão") || error.contains("declara") {
        "Declare no manifesto exatamente as permissões que a tela e as ferramentas usam (storage, http, notify, voice, emma) e tente de novo."
    } else if error.contains("slug") || error.contains("inválido") || error.contains("Inválid") {
        "Confira os nomes: id do plug-in em letras minúsculas, números e hífen; ferramenta e configuração em letras minúsculas, números e underline."
    } else if error.contains("Não existe plug-in") {
        "Liste os plug-ins com plugin_list para ver os ids que existem antes de tentar de novo."
    } else if error.contains("desativado") {
        "O plug-in está desativado: ative com plugin_set_enabled se ele quiser usar, ou avise que está desligado."
    } else {
        "Corrija o que o erro aponta e tente de novo nesta mesma tarefa."
    };
    format!("A ferramenta {tool} falhou: {error} Nada foi criado nem alterado por esta chamada. Como corrigir: {fix} Não diga que ficou pronto sem um recibo de sucesso; se não der para corrigir, conte exatamente o que ficou pendente.")
}

pub fn run(env: &mut Env, call: &Call) -> Result<Outcome> {
    if let Some(out) = run_plugin(env, call) {
        return match out {
            Err(crate::Error(e)) => err(plugin_error_hint(&call.name, &e)),
            ok => ok,
        };
    }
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
            if media::is(env.root, &i.path) {
                // O motor junta a imagem a esta resposta.
                return Ok(Outcome { content: format!("{} está logo abaixo.", i.path), detail: "aberto para ver".into(), target: i.path });
            }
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
            if existed && files::read_text(env.root, &i.path).is_ok_and(|old| old == full) {
                if let Some(b) = i.base {
                    env.db.set_base_file(env.project_id, &norm(&i.path), b)?;
                }
                return same(&i.path);
            }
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
            if i.old_text == i.new_text {
                return same(&i.path);
            }
            let n = files::write_bytes(env.root, &i.path, text.replacen(&i.old_text, &i.new_text, 1).as_bytes())?;
            let detail = format!("Editado: {n} bytes, conferido no disco");
            Ok(Outcome { content: format!("{}: {detail}", i.path), target: i.path, detail })
        }
        "copy_file" => {
            #[derive(Deserialize)]
            struct In {
                from: String,
                to: String,
            }
            let i: In = parse(&call.input)?;
            not_mirror(&i.to)?;
            must_read_base(env, &i.to)?;
            let n = media::copy(env.root, &i.from, &i.to)?;
            let detail = format!("Copiado de {}: {n} bytes, conferido no disco", i.from);
            Ok(Outcome { content: format!("{}: {detail}", i.to), target: i.to, detail })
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
            let mut m = env.db.memory(env.memory)?;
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
                env.db.save_memory(env.memory, &m)?;
            }
            let items = env.db.memory_items(env.memory)?;
            for (list, done) in [(&i.done, true), (&i.pending, false)] {
                for text in list.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
                    let id = items.iter().find(|x| x.text.eq_ignore_ascii_case(text)).map(|x| x.id.clone());
                    env.db.save_memory_item(&MemoryItem {
                        id: id.unwrap_or_else(new_id),
                        project_id: env.memory.into(),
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
        "search_memory" => {
            let q = call.input["query"].as_str().unwrap_or("");
            let (n, content) = memory::search(env.db, q, env.conversation_id)?;
            Ok(Outcome { target: q.into(), detail: format!("{n} achados"), content })
        }
        "remember" => {
            #[derive(Deserialize)]
            struct In {
                #[serde(default)]
                add: Vec<String>,
                #[serde(default)]
                forget: Vec<String>,
            }
            let i: In = parse(&call.input)?;
            if env.db.project(env.project_id)?.closed {
                return err("Esta conversa leu um workspace fechado, então nada dela vai para a memória geral.");
            }
            if i.add.iter().any(|t| keys::holds_key(t)) {
                return err("Chave de API não vai para a memória. Ela é cadastrada em Configurações.");
            }
            let (n, gone) = memory::remember(env.db, &i.add, &i.forget)?;
            if n + gone == 0 {
                return err("Nada mudou na memória geral: o item já existia ou não foi encontrado.");
            }
            let mut parts = vec![];
            if n > 0 { parts.push(format!("guardou: {}", i.add.join("; "))) }
            if gone > 0 { parts.push(format!("esqueceu {gone}")) }
            let detail = parts.join(", ");
            Ok(Outcome { target: "Memória geral".into(), content: format!("Memória geral: {detail}"), detail })
        }
        "look_workspace" => {
            #[derive(Deserialize)]
            struct In {
                workspace: String,
                path: Option<String>,
                #[serde(default)]
                offset: usize,
            }
            let i: In = parse(&call.input)?;
            let p = workspace(env.db, &i.workspace)?;
            if p.closed {
                let name = p.name.to_lowercase();
                if !env.db.messages(env.conversation_id)?.iter().any(|m| m.role == "user" && m.text.to_lowercase().contains(&name)) {
                    return err(format!("O workspace \"{}\" tem a memória fechada e ele não pediu para abrir. Só leia se ele citar esse nome.", p.name));
                }
                // O que for lido fica nesta conversa: ela também se fecha, e a busca e a memória geral não a alcançam.
                env.db.set_closed(env.project_id, true)?;
            }
            let root = std::path::PathBuf::from(&p.folder);
            if !root.is_dir() {
                return err(format!("A pasta de \"{}\" não foi encontrada.", p.name));
            }
            if let Some(path) = i.path.filter(|p| !p.trim().is_empty()) {
                let text = files::read_text(&root, &path)?;
                if keys::holds_key(&text) {
                    return err("Este arquivo guarda chaves de API, então o app não mostra o conteúdo.");
                }
                let total = text.chars().count();
                let mut content: String = text.chars().skip(i.offset).take(READ_CHARS).collect();
                let end = i.offset + content.chars().count();
                if end < total {
                    content.push_str(&format!("\n\n[Mostrados os caracteres {} a {end} de {total}. Continue com offset {end}.]", i.offset));
                }
                return Ok(Outcome { target: format!("{}/{path}", p.name), detail: format!("{total} caracteres"), content });
            }
            let m = env.db.memory(&p.id)?;
            let mut c = format!("Status: {}\nOnde paramos: {}\nInstruções: {}\n", m.status, m.where_stopped, m.work_instructions);
            for x in env.db.memory_items(&p.id)? {
                c.push_str(&format!("- [{}] {}\n", if x.done { "feito" } else { "pendente" }, x.text));
            }
            let code = memory::code_summary(env.db, &p.id)?;
            if !code.is_empty() {
                c.push_str(&format!("No Code: {code}\n"));
            }
            for r in env.db.records(&p.id)? {
                c.push_str(&format!("Ficha {} ({}): {}\n", r.name, r.kind, memory::clip(&r.content, 300)));
            }
            let l: Vec<_> = files::list(&root)?.into_iter().filter(|f| !mirror::is_mirror(&f.path)).collect();
            c.push_str("Arquivos:\n");
            c.extend(l.iter().take(500).map(|f| format!("- {} ({} bytes)\n", f.path, f.size)));
            Ok(Outcome { target: p.name, detail: format!("{} arquivos", l.len()), content: c })
        }
        other => err(format!("Ferramenta desconhecida: {other}")),
    }
}

/// Workspace pelo nome. Conversa solta não é workspace.
pub fn workspace(db: &Db, name: &str) -> Result<Project> {
    let all: Vec<_> = db.projects()?.into_iter().filter(|p| p.kind != "chat").collect();
    let want = name.trim().to_lowercase();
    match all.iter().find(|p| p.name.to_lowercase() == want) {
        Some(p) => Ok(p.clone()),
        None => err(format!("Não existe o workspace \"{name}\". Os que existem: {}. Criar ou vincular é com ele, no menu de Projetos.",
            all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

pub fn norm(path: &str) -> String {
    path.trim().replace('\\', "/").trim_start_matches("./").to_string()
}

/// Gravar o mesmo conteúdo não é trabalho feito, e não vira recibo.
fn same<T>(path: &str) -> Result<T> {
    err(format!("{}: \"{path}\" já estava exatamente assim. Se era para mudar, grave o conteúdo novo; se já estava certo, diga que não precisou mexer.", crate::ledger::SAME))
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
