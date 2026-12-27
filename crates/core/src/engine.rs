//! Motor de tarefas. Cada pedido vira uma tarefa própria, separada do chat, então várias rodam
//! ao mesmo tempo e a conversa continua livre. Cada passo é salvo antes do próximo começar.

use crate::db::{new_id, now, Db};
use crate::gate::{self, Facts, Rule};
use crate::model::*;
use crate::provider::{self, Delta, Failure, Request, Stop};
use crate::secrets::SecretStore;
use crate::{context, err, files, mirror, tools, Error, Result};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Abaixo disto não vale começar uma resposta: ela sairia cortada.
const MIN_OUTPUT: i64 = 1500;
const MAX_TURNS: usize = 80;
/// Trabalhos em segundo plano que uma mensagem pode abrir, cada um com o próprio limite de gasto.
const MAX_WORKS: usize = 4;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Task { task: Task },
    Delta { task_id: String, text: String },
    /// Troca o texto mostrado até aqui (uma resposta foi descartada ou refeita).
    Replace { task_id: String, text: String },
    /// O que está acontecendo agora, para a tela nunca parecer travada.
    Activity { task_id: String, text: String },
    Action { action: Action },
    Memory { project_id: String },
}

pub trait EventSink: Send + Sync {
    fn emit(&self, e: Event);
}

pub struct Engine {
    pub db: Db,
    pub secrets: Box<dyn SecretStore>,
    projects_dir: RwLock<PathBuf>,
    sink: Box<dyn EventSink>,
    running: Mutex<HashMap<String, CancellationToken>>,
    /// Uma escrita por vez em cada projeto, mesmo com tarefas paralelas.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Recados para trabalhos rodando. Sem entrada, o trabalho já não aceita recado.
    notes: Mutex<HashMap<String, Vec<String>>>,
    mirror: Mutex<()>,
    /// App web aberto na prévia.
    pub site: Mutex<Option<crate::preview::Site>>,
    rt: tokio::runtime::Handle,
}

enum End {
    Done(Option<String>),
    Stopped,
    Budget(String),
    Failed(String),
}

pub struct Start<'a> {
    pub conversation_id: &'a str,
    pub text: &'a str,
    pub profile_id: &'a str,
}

/// Código curto de um trabalho, para o modelo citar.
pub fn short(id: &str) -> &str {
    id.get(id.len().saturating_sub(6)..).unwrap_or(id)
}

impl Engine {
    pub fn new(
        db_path: &Path,
        projects_dir: PathBuf,
        secrets: Box<dyn SecretStore>,
        sink: Box<dyn EventSink>,
        rt: tokio::runtime::Handle,
    ) -> Result<Arc<Self>> {
        let db = Db::open(db_path)?;
        std::fs::create_dir_all(&projects_dir)?;
        db.mark_interrupted()?;
        let e = Engine {
            db,
            secrets,
            projects_dir: RwLock::new(projects_dir.clone()),
            sink,
            running: Default::default(),
            locks: Default::default(),
            notes: Default::default(),
            mirror: Default::default(),
            site: Default::default(),
            rt,
        };
        e.adopt(&projects_dir)?;
        if e.db.projects()?.is_empty() {
            e.create_project("Geral", "", None)?;
        }
        Ok(Arc::new(e))
    }

    pub fn create_project(&self, name: &str, instructions: &str, folder: Option<&str>) -> Result<Project> {
        let name = name.trim();
        if name.is_empty() {
            return err("Dê um nome ao projeto.");
        }
        let id = new_id();
        let dir = match folder.filter(|f| !f.trim().is_empty()) {
            Some(f) => PathBuf::from(f),
            None => {
                let slug: String =
                    name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '-' }).collect();
                let slug = match slug.trim() {
                    "" => "projeto",
                    s => s,
                };
                free_dir(&self.projects_dir.read().unwrap(), slug)
            }
        };
        // Pasta que já foi projeto: volta com memória, fichas e conversas em vez de começar do zero.
        if let Some(s) = mirror::read_snapshot(&dir)? {
            if let Some(p) = self.db.projects()?.iter().find(|p| p.id == s.project.id) {
                return err(format!("Esta pasta já é do projeto \"{}\".", p.name));
            }
            self.db.revive_project(&s.project.id)?;
            return mirror::restore(&self.db, s, &dir, false);
        }
        std::fs::create_dir_all(&dir)?;
        self.db.save_project(&id, name, instructions, &dir.to_string_lossy())
    }

    /// Traz de volta os projetos que estão na pasta e este banco nunca viu.
    fn adopt(&self, dir: &Path) -> Result<usize> {
        let mut n = 0;
        let Ok(rd) = std::fs::read_dir(dir) else { return Ok(0) };
        for d in rd.flatten().map(|d| d.path()).filter(|d| d.is_dir()) {
            // Um projeto ilegível não impede de abrir os outros; a pasta dele fica intacta.
            let Ok(Some(s)) = mirror::read_snapshot(&d) else { continue };
            if !self.db.project_known(&s.project.id)? {
                mirror::restore(&self.db, s, &d, false)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Passa a guardar os projetos em outra pasta, como a de Documentos do Android: recupera os que
    /// já estão lá e copia para ela os que estavam na anterior. As cópias antigas não são apagadas.
    pub fn use_dir(&self, dir: &Path) -> Result<()> {
        let old = self.projects_dir.read().unwrap().clone();
        if old == dir {
            return Ok(());
        }
        if !self.running.lock().unwrap().is_empty() {
            return err("Espere as tarefas terminarem para mudar a pasta dos projetos.");
        }
        std::fs::create_dir_all(dir)?;
        let before = self.db.projects()?;
        if self.adopt(dir)? > 0 {
            // O projeto "Geral" criado na instalação só sai se ninguém o usou.
            for p in &before {
                let root = PathBuf::from(&p.folder);
                let unused = p.name == "Geral"
                    && self.db.conversations(&p.id)?.is_empty()
                    && files::list(&root)?.is_empty()
                    && self.db.records(&p.id)?.is_empty();
                if unused {
                    self.db.soft_delete("projects", &p.id)?;
                }
            }
        }
        for p in self.db.projects()? {
            let from = PathBuf::from(&p.folder);
            if !from.starts_with(&old) || !from.is_dir() {
                continue;
            }
            self.sync(&p.id)?;
            let to = free_dir(dir, &mirror::safe_name(&p.name));
            files::copy_tree(&from, &to)?;
            self.db.save_project(&p.id, &p.name, &p.instructions, &to.to_string_lossy())?;
            self.sync(&p.id)?;
        }
        *self.projects_dir.write().unwrap() = dir.into();
        Ok(())
    }

    /// Cria um projeto a partir de um zip exportado.
    pub fn import_project(&self, name: &str, zip: &[u8]) -> Result<Project> {
        let dir = free_dir(&self.projects_dir.read().unwrap(), &mirror::safe_name(name));
        std::fs::create_dir_all(&dir)?;
        let made = files::import_zip(&dir, zip).and_then(|_| match mirror::read_snapshot(&dir)? {
            Some(s) => {
                let copy = self.db.project_known(&s.project.id)?;
                mirror::restore(&self.db, s, &dir, copy)
            }
            None => self.db.save_project(&new_id(), name, "", &dir.to_string_lossy()),
        });
        if made.is_err() {
            // Pasta criada agora, só com o que veio deste zip.
            let _ = std::fs::remove_dir_all(&dir);
        }
        made
    }

    /// Mantém a pasta do projeto igual ao banco, trazendo o que foi editado fora do app.
    pub fn sync(&self, project_id: &str) -> Result<()> {
        let _one = self.mirror.lock().unwrap_or_else(|e| e.into_inner());
        mirror::sync(&self.db, project_id, &self.root(project_id)?)
    }

    pub fn root(&self, project_id: &str) -> Result<PathBuf> {
        let p = PathBuf::from(self.db.project(project_id)?.folder);
        if !p.is_dir() {
            return err(format!("A pasta do projeto não foi encontrada: {}", p.display()));
        }
        Ok(p)
    }

    pub fn start(self: &Arc<Self>, s: Start) -> Result<Task> {
        let text = s.text.trim();
        if text.is_empty() {
            return err("Escreva uma mensagem.");
        }
        let conv = self.db.conversation(s.conversation_id)?;
        let project = self.db.project(&conv.project_id)?;
        let root = self.root(&project.id)?;
        let profile = self.db.profile(s.profile_id)?;
        let Some(model_id) = profile.model_id.clone() else {
            return err(format!("Escolha um modelo para o perfil {} nas configurações.", profile.name));
        };
        self.access(&self.db.model(&model_id)?)?;
        self.sync(&project.id)?;
        let task = Task {
            id: new_id(),
            conversation_id: conv.id.clone(),
            project_id: project.id.clone(),
            parent_id: None,
            profile_id: profile.id.clone(),
            model_id,
            request: text.into(),
            status: "running".into(),
            error: None,
            warning: None,
            limit_usd: self.db.task_limit(),
            cost_usd: 0.0,
            created_at: now(),
        };
        self.add(&task, &profile, &project, &root)?;
        self.db.add_message(&conv.id, &task.id, "user", text)?;
        self.db.add_message(&conv.id, &task.id, "assistant", "")?;
        let title = if conv.title.is_empty() { text.chars().take(48).collect() } else { conv.title };
        self.db.save_conversation(&conv.id, &project.id, &title, &profile.id)?;
        self.spawn(task.id.clone());
        self.db.task(&task.id)
    }

    fn add(&self, task: &Task, profile: &Profile, project: &Project, root: &Path) -> Result<()> {
        let mut built = context::build(&self.db, task, root)?;
        for m in &mut built.messages {
            if let Msg::User { blocks, .. } = m {
                for b in blocks {
                    *b = self.hide_keys(std::mem::take(b))?;
                }
            }
        }
        self.db.add_task(task, &context::system(profile, project, task.parent_id.is_none()))?;
        for m in &built.messages {
            self.db.add_step(&task.id, m)?;
        }
        Ok(())
    }

    /// Uma chave cadastrada nunca vai para o modelo, mesmo escrita num arquivo ou colada na conversa.
    fn hide_keys(&self, mut text: String) -> Result<String> {
        for p in self.db.providers()? {
            if let Some(k) = self.secrets.get(&p.id)?.filter(|k| k.len() >= 12 && text.contains(k.as_str())) {
                text = text.replace(&k, "[chave de API escondida pelo app]");
            }
        }
        Ok(text)
    }

    /// Abre um trabalho em segundo plano a partir de uma mensagem da conversa.
    fn start_work(self: &Arc<Self>, parent: &Task, title: &str, brief: &str) -> Result<()> {
        let task = Task {
            id: new_id(),
            parent_id: Some(parent.id.clone()),
            request: format!("{}\n\n{}", title.trim(), brief.trim()),
            limit_usd: self.db.task_limit(),
            cost_usd: 0.0,
            created_at: now(),
            ..parent.clone()
        };
        let project = self.db.project(&task.project_id)?;
        self.add(&task, &self.db.profile(&task.profile_id)?, &project, &self.root(&project.id)?)?;
        self.db.add_message(&task.conversation_id, &task.id, "work", "")?;
        self.sink.emit(Event::Task { task: task.clone() });
        self.spawn(task.id);
        Ok(())
    }

    /// Executa as ferramentas que só existem na conversa. Devolve (alvo, detalhe).
    fn front_tool(self: &Arc<Self>, task: &Task, call: &Call, shown: &mut String) -> Result<(String, String)> {
        let get = |k: &str| call.input[k].as_str().map(str::trim).filter(|v| !v.is_empty()).ok_or_else(|| Error(format!("Falta o campo {k}.")));
        let say = get("say")?;
        if gate::claims_work(say) {
            return err("O campo say diz que algo já foi feito, mas o trabalho ainda vai começar. Reescreva e chame de novo. Nada começou.");
        }
        let out = if call.name == "start_work" {
            let (title, brief) = (get("title")?, get("brief")?);
            let works = self.db.actions(&task.id)?.iter().filter(|a| a.ok && a.tool == "start_work").count();
            if works >= MAX_WORKS {
                return err(format!("Cada mensagem abre até {MAX_WORKS} trabalhos. Junte o resto em um deles ou espere."));
            }
            self.speak(&task.id, shown, say)?;
            self.start_work(task, title, brief)?;
            (title.to_string(), "Começou em segundo plano".to_string())
        } else {
            let (code, note) = (get("work")?, get("note")?);
            let running = self.db.running_works(&task.project_id)?;
            let Some(w) = running.iter().find(|w| short(&w.id) == code) else {
                return err(format!("O trabalho {code} não está rodando. Se ainda for preciso, comece outro com start_work."));
            };
            match self.notes.lock().unwrap().get_mut(&w.id) {
                Some(n) => n.push(note.into()),
                None => return err(format!("O trabalho {code} acabou de terminar. Comece outro com start_work.")),
            }
            self.speak(&task.id, shown, say)?;
            (w.request.lines().next().unwrap_or("").to_string(), format!("Recado entregue: {note}"))
        };
        Ok(out)
    }

    /// Mostra a fala que veio junto da ferramenta, se ela ainda não falou nada.
    fn speak(&self, id: &str, shown: &mut String, say: &str) -> Result<()> {
        if shown.trim().is_empty() {
            *shown = say.into();
            self.db.set_reply(id, shown)?;
            self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
        }
        Ok(())
    }

    /// Passa os recados pendentes para a tarefa. Com `closing`, sem recado ela para de aceitar novos.
    fn take_notes(&self, id: &str, closing: bool, msgs: &mut Vec<Msg>) -> Result<bool> {
        let got = {
            let mut all = self.notes.lock().unwrap();
            let got = all.get_mut(id).map(std::mem::take).unwrap_or_default();
            if closing && got.is_empty() {
                all.remove(id);
            }
            got
        };
        for n in &got {
            self.push(id, msgs, note_msg(n))?;
        }
        Ok(!got.is_empty())
    }

    /// Continua uma tarefa parada, com mais limite se o motivo foi o gasto.
    pub fn resume(self: &Arc<Self>, task_id: &str, extra_usd: f64) -> Result<Task> {
        let t = self.db.task(task_id)?;
        if t.status == "running" || t.status == "done" {
            return err("Esta tarefa não está parada.");
        }
        if !(0.0..=1000.0).contains(&extra_usd) {
            return err("Valor de limite inválido.");
        }
        self.access(&self.db.model(&t.model_id)?)?;
        if extra_usd > 0.0 {
            self.db.raise_limit(task_id, extra_usd)?;
        }
        let t = self.db.set_task(task_id, "running", None, None)?;
        self.sink.emit(Event::Task { task: t.clone() });
        self.spawn(task_id.into());
        Ok(t)
    }

    pub fn stop(&self, task_id: &str) {
        if let Some(c) = self.running.lock().unwrap().get(task_id) {
            c.cancel();
        }
    }

    fn access(&self, model: &Model) -> Result<(Provider, String)> {
        let p = self.db.provider(&model.provider_id)?;
        match self.secrets.get(&p.id)? {
            Some(k) => Ok((p, k)),
            // Servidores locais (Ollama, LM Studio) costumam não pedir chave.
            None if p.kind == "openai" => Ok((p, String::new())),
            None => err(format!("Falta a chave de API de {}. Cadastre em Configurações.", p.name)),
        }
    }

    fn spawn(self: &Arc<Self>, task_id: String) {
        let token = CancellationToken::new();
        self.notes.lock().unwrap().insert(task_id.clone(), vec![]);
        self.running.lock().unwrap().insert(task_id.clone(), token.clone());
        let me = self.clone();
        self.rt.spawn(async move {
            let inner = me.clone();
            let id = task_id.clone();
            // Tarefa própria: um pânico aqui vira erro visível, não uma tarefa "rodando" para sempre.
            let end = match me.rt.spawn(async move { inner.run(&id, token).await }).await {
                Ok(Ok(e)) => e,
                Ok(Err(e)) => End::Failed(e.0),
                Err(e) => End::Failed(format!("Erro interno do app: {e}")),
            };
            me.running.lock().unwrap().remove(&task_id);
            // Recado que chegou quando a tarefa parava fica guardado para a retomada.
            let left = me.notes.lock().unwrap().remove(&task_id).unwrap_or_default();
            if !left.is_empty() && me.db.steps(&task_id).is_ok_and(|s| !matches!(s.last(), Some(Msg::Assistant { .. }))) {
                for n in &left {
                    let _ = me.db.add_step(&task_id, &note_msg(n));
                }
            }
            let (status, error, warning) = match end {
                End::Done(w) => ("done", None, w),
                End::Stopped => ("stopped", Some("Você parou esta tarefa.".to_string()), None),
                End::Budget(m) => ("paused_budget", Some(m), None),
                End::Failed(m) => ("failed", Some(m), None),
            };
            if status == "done" {
                // O aviso de pronto entra no fim da conversa, na hora em que ficou pronto.
                if let (Ok(t), Ok(m)) = (me.db.task(&task_id), me.db.reply(&task_id)) {
                    if t.parent_id.is_some() && !m.text.trim().is_empty() {
                        let _ = me.db.add_message(&t.conversation_id, &t.id, "assistant", &m.text);
                    }
                }
            }
            if let Ok(task) = me.db.set_task(&task_id, status, error.as_deref(), warning.as_deref()) {
                let _ = me.sync(&task.project_id);
                me.sink.emit(Event::Task { task });
            }
        });
    }

    fn lock_for(&self, project_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.locks.lock().unwrap().entry(project_id.into()).or_default().clone()
    }

    async fn run(self: &Arc<Self>, id: &str, cancel: CancellationToken) -> Result<End> {
        let task = self.db.task(id)?;
        let system = self.db.task_system(id)?;
        let root = self.root(&task.project_id)?;
        let front = task.parent_id.is_none();
        let profile = self.db.profile(&task.profile_id)?;
        // Na conversa vale a rapidez; o esforço do perfil vai para o trabalho.
        let effort = if front { "low" } else { profile.effort.as_str() };
        let model = self.db.model(&task.model_id)?;
        let (prov, key) = self.access(&model)?;
        let defs = tools::defs(front);
        let idle = Duration::from_secs(self.db.idle_secs().max(1));
        let mut unread = context::oversized_base(&self.db, &task.project_id, &root)?;
        let mut msgs = self.db.steps(id)?;
        let mut shown = self.db.reply(id)?.text;
        self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });

        // Retomada: o app fechou entre pedir a ferramenta e guardar o resultado.
        if let Some(Msg::Assistant { calls, .. }) = msgs.last() {
            if !calls.is_empty() {
                let results = calls
                    .iter()
                    .map(|c| CallResult {
                        id: c.id.clone(),
                        content: "O app parou antes de confirmar esta ação. Confira com read_file ou list_files se ela aconteceu antes de repetir.".into(),
                        is_error: true,
                    })
                    .collect();
                self.push(id, &mut msgs, Msg::Results { results })?;
            } else {
                return self.finish(&shown);
            }
        }

        let mut used_rules: HashSet<Rule> = HashSet::new();
        let mut cuts = 0;
        // (caracteres enviados, tokens de entrada) da última volta, para prever o custo da próxima.
        let mut last: Option<(usize, i64)> = None;

        for _ in 0..MAX_TURNS {
            if cancel.is_cancelled() {
                return Ok(End::Stopped);
            }
            self.take_notes(id, false, &mut msgs)?;
            let spent = self.db.task(id)?.cost_usd;
            let limit = self.db.task(id)?.limit_usd;
            let max_tokens = match affordable(&model, limit - spent, provider::chars_of(&system, &msgs), last) {
                Some(n) => n,
                None => {
                    return Ok(End::Budget(format!(
                        "Pausei em US$ {spent:.2} para não passar de US$ {limit:.2}. O que já foi feito está salvo."
                    )))
                }
            };

            // O trabalho mostra só o aviso final; a conversa vai somando o que ela diz.
            let before = if front { shown.clone() } else { String::new() };
            let glue = if before.is_empty() { "" } else { "\n\n" };
            let reply = {
                let mut attempt = 0;
                loop {
                    let fresh = Mutex::new(true);
                    let on = |d: Delta| match d {
                        Delta::Text(t) => {
                            let first = std::mem::replace(&mut *fresh.lock().unwrap(), false);
                            let text = if first { format!("{glue}{t}") } else { t.to_string() };
                            self.sink.emit(Event::Delta { task_id: id.into(), text });
                        }
                        Delta::Thinking => self.activity(id, "Pensando"),
                        Delta::Tool(n) => self.activity(id, preparing(n)),
                    };
                    self.activity(id, "Esperando o modelo");
                    let req = Request {
                        base_url: &prov.base_url,
                        key: &key,
                        model: &model,
                        effort,
                        system: &system,
                        messages: &msgs,
                        tools: &defs,
                        max_tokens,
                        idle,
                    };
                    let out = tokio::select! {
                        r = provider::turn(&prov.kind, req, &on) => r,
                        _ = cancel.cancelled() => {
                            // O provedor pode cobrar o que já leu; conta a entrada como estimativa.
                            let u = Usage { input: provider::estimate_tokens(provider::chars_of(&system, &msgs)), estimated: true, ..Default::default() };
                            self.db.add_usage(id, &model, &u)?;
                            return Ok(End::Stopped);
                        }
                    };
                    match out {
                        Ok(r) => break r,
                        Err(f) => {
                            if let Some(u) = &f.usage {
                                self.db.add_usage(id, &model, u)?;
                            }
                            self.sink.emit(Event::Replace { task_id: id.into(), text: before.clone() });
                            attempt += 1;
                            if !f.retryable || attempt > 2 {
                                return Ok(End::Failed(f.message));
                            }
                            if self.wait_retry(id, &f, attempt, &cancel).await {
                                return Ok(End::Stopped);
                            }
                        }
                    }
                }
            };
            self.db.add_usage(id, &model, &reply.usage)?;
            let u = &reply.usage;
            last = Some((provider::chars_of(&system, &msgs), u.input + u.cache_read + u.cache_write));
            if let Ok(task) = self.db.task(id) {
                self.sink.emit(Event::Task { task });
            }

            let text = reply.text.trim().to_string();
            if !text.is_empty() {
                shown = format!("{before}{glue}{text}");
                self.db.set_reply(id, &shown)?;
            }

            match reply.stop {
                Stop::Refused => {
                    return Ok(End::Failed(format!(
                        "O modelo recusou este pedido pelas regras do provedor{}. Você pode reformular ou trocar o modelo do perfil.",
                        reply.note.map(|n| format!(" ({n})")).unwrap_or_default()
                    )))
                }
                Stop::MaxTokens => {
                    cuts += 1;
                    if cuts > 6 {
                        return Ok(End::Failed("As respostas estão sendo cortadas pelo tamanho máximo do modelo. Aumente o máximo de saída nas configurações.".into()));
                    }
                    // Uma ferramenta cortada no meio não roda e não volta para o histórico.
                    if !text.is_empty() {
                        self.push(id, &mut msgs, Msg::Assistant { text, calls: vec![], raw: None })?;
                    }
                    self.push(id, &mut msgs, Msg::user("[Conferência do app] Sua resposta foi cortada pelo tamanho. Se havia uma ferramenta no meio, ela não foi executada. Continue de onde parou, sem repetir. Para arquivos longos, grave em partes menores: write_file e depois mode \"append\"."))?;
                }
                Stop::Tools => {
                    self.push(id, &mut msgs, Msg::Assistant { text, calls: reply.calls.clone(), raw: reply.raw })?;
                    let lock = self.lock_for(&task.project_id);
                    let mut results = vec![];
                    for call in &reply.calls {
                        self.activity(id, preparing(&call.name));
                        if matches!(call.name.as_str(), "start_work" | "adjust_work") && front {
                            let (target, ok, detail) = match self.front_tool(&task, call, &mut shown) {
                                Ok((t, d)) => (t, true, d),
                                Err(Error(e)) => (call.input["title"].as_str().unwrap_or("").to_string(), false, e),
                            };
                            let action = self.db.add_action(id, &call.name, &target, ok, &detail)?;
                            self.sink.emit(Event::Action { action });
                            results.push(CallResult { id: call.id.clone(), content: detail, is_error: !ok });
                            continue;
                        }
                        let _one = lock.lock().await;
                        let mut env = tools::Env { db: &self.db, project_id: &task.project_id, root: &root, unread_base: &mut unread };
                        let (target, ok, detail, content) = match if front && tools::is_write(&call.name) { err("Na conversa, arquivos são gravados com start_work. Nada foi gravado.") } else { tools::run(&mut env, call) } {
                            Ok(o) => (o.target, true, o.detail, o.content),
                            Err(Error(e)) => (tools::target_of(&call.input), false, e.clone(), e),
                        };
                        let action = self.db.add_action(id, &call.name, &target, ok, &detail)?;
                        self.sink.emit(Event::Action { action });
                        if ok && tools::changes_something(&call.name) {
                            self.sink.emit(Event::Memory { project_id: task.project_id.clone() });
                        }
                        results.push(CallResult { id: call.id.clone(), content: self.hide_keys(content)?, is_error: !ok });
                    }
                    let spoke = results.iter().all(|r| !r.is_error)
                        && reply.calls.iter().any(|c| matches!(c.name.as_str(), "start_work" | "adjust_work"))
                        && reply.calls.iter().all(|c| matches!(c.name.as_str(), "start_work" | "adjust_work" | "update_memory" | "save_records"));
                    self.push(id, &mut msgs, Msg::Results { results })?;
                    // Já respondeu e o trabalho está rodando: a conversa fica livre sem outra volta ao modelo.
                    if front && spoke {
                        return self.finish(&shown);
                    }
                }
                Stop::End => {
                    let acts = self.db.actions(id)?;
                    let ok: Vec<_> = acts.iter().filter(|a| a.ok).collect();
                    let last_write = ok.iter().rposition(|a| tools::is_write(&a.tool));
                    let last_mem = ok.iter().rposition(|a| a.tool == "update_memory");
                    let facts = Facts {
                        request: &task.request,
                        reply: &text,
                        wrote_files: last_write.is_some(),
                        changed_anything: ok.iter().any(|a| tools::changes_something(&a.tool)),
                        memory_updated_after_write: last_mem > last_write,
                        front,
                        work_running: ok.iter().any(|a| matches!(a.tool.as_str(), "start_work" | "adjust_work"))
                            || !self.db.running_works(&task.project_id)?.is_empty(),
                        past_writes: self.db.has_writes(&task.project_id)?,
                    };
                    let verdict = gate::check(&facts);
                    // Depois destes avisos, um simples "ok" não entra na conversa.
                    if (used_rules.contains(&Rule::LongTextInChat) || used_rules.contains(&Rule::PromisedWithoutStarting)) && text.trim_end_matches(['.', '!']).eq_ignore_ascii_case("ok") {
                        shown = before.clone();
                        self.db.set_reply(id, &shown)?;
                        self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
                    }
                    let raw_msg = Msg::Assistant { text: text.clone(), calls: vec![], raw: reply.raw };
                    let end = match verdict {
                        Some(rule) if used_rules.insert(rule) => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            self.push(id, &mut msgs, Msg::user(rule.nudge()))?;
                            if rule == Rule::ClaimedWithoutDoing {
                                shown = before;
                                self.db.set_reply(id, &shown)?;
                                self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
                            }
                            self.activity(id, "Conferindo se foi feito mesmo");
                            continue;
                        }
                        Some(Rule::ClaimedWithoutDoing) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            End::Done((!facts.past_writes).then(|| "A resposta fala em algo feito, mas o app não registrou nenhuma gravação nesta tarefa.".into()))
                        }
                        Some(Rule::PromisedWithoutStarting) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            End::Done(Some("Ela disse que ia fazer, mas nenhum trabalho começou. Peça de novo.".into()))
                        }
                        Some(Rule::MemoryBehind) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            End::Done(Some("Os arquivos foram gravados, mas a memória do projeto não foi atualizada pelo modelo. O registro de tarefas guarda o que foi feito.".into()))
                        }
                        _ => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            self.finish(&shown)?
                        }
                    };
                    if self.take_notes(id, true, &mut msgs)? {
                        continue;
                    }
                    return Ok(end);
                }
            }
        }
        Ok(End::Failed(format!("A tarefa passou de {MAX_TURNS} passos sem terminar. O que foi feito está salvo e dá para continuar.")))
    }

    fn finish(&self, shown: &str) -> Result<End> {
        if shown.trim().is_empty() {
            return Ok(End::Done(Some("O modelo terminou sem escrever resposta. Veja o registro das ações.".into())));
        }
        Ok(End::Done(None))
    }

    fn push(&self, id: &str, msgs: &mut Vec<Msg>, m: Msg) -> Result<()> {
        self.db.add_step(id, &m)?;
        msgs.push(m);
        Ok(())
    }

    fn activity(&self, id: &str, text: &str) {
        self.sink.emit(Event::Activity { task_id: id.into(), text: text.into() });
    }

    /// Devolve `true` se a pessoa parou a tarefa durante a espera.
    async fn wait_retry(&self, id: &str, f: &Failure, attempt: u32, cancel: &CancellationToken) -> bool {
        let wait = f.retry_after.unwrap_or(Duration::from_secs(2u64.pow(attempt))).min(Duration::from_secs(60));
        self.activity(id, &format!("{} Tentando de novo em {}s ({attempt} de 2)", f.message, wait.as_secs()));
        tokio::select! {
            _ = tokio::time::sleep(wait) => false,
            _ = cancel.cancelled() => true,
        }
    }

    /// Só para conferir caminhos vindos da tela.
    pub fn import_file(&self, project_id: &str, path: &str, bytes: &[u8]) -> Result<u64> {
        files::write_bytes(&self.root(project_id)?, path, bytes)
    }
}

fn note_msg(note: &str) -> Msg {
    Msg::user(format!("[Recado dele, durante o trabalho] {note}"))
}

/// Primeiro nome de pasta livre: "Nome", "Nome 2", "Nome 3"...
fn free_dir(base: &Path, name: &str) -> PathBuf {
    let mut d = base.join(name);
    let mut n = 2;
    while d.exists() {
        d = base.join(format!("{name} {n}"));
        n += 1;
    }
    d
}

fn preparing(tool: &str) -> &'static str {
    match tool {
        "write_file" => "Escrevendo arquivo",
        "edit_file" => "Editando arquivo",
        "read_file" => "Lendo arquivo",
        "list_files" => "Olhando a pasta",
        "update_memory" => "Atualizando a memória",
        "save_records" => "Atualizando as fichas",
        "start_work" | "adjust_work" => "Combinando o trabalho",
        "read_records" => "Consultando as fichas",
        _ => "Trabalhando",
    }
}

/// Quantos tokens de saída cabem no que resta do limite. `None` se não dá para começar.
fn affordable(m: &Model, left: f64, chars: usize, last: Option<(usize, i64)>) -> Option<i64> {
    let (known, new) = match last {
        Some((c, t)) => (t, provider::estimate_tokens(chars.saturating_sub(c))),
        None => (0, provider::estimate_tokens(chars)),
    };
    // Sem cache garantido, a previsão usa o preço cheio: melhor pausar antes do que passar do limite.
    let cost_in = m.cost(&Usage { input: known, cache_write: new, ..Default::default() });
    let left = left - cost_in;
    if m.price_out <= 0.0 {
        return (left >= 0.0).then_some(m.max_output);
    }
    let unit = m.cost(&Usage { input: known + new, output: 1_000_000, ..Default::default() }) - m.cost(&Usage { input: known + new, ..Default::default() });
    let n = ((left / unit * 1_000_000.0).floor() as i64).min(m.max_output);
    (n >= MIN_OUTPUT.min(m.max_output)).then_some(n)
}
