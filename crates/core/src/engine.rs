//! Motor de tarefas. Cada pedido vira uma tarefa própria, separada do chat, então várias rodam
//! ao mesmo tempo e a conversa continua livre. Cada passo é salvo antes do próximo começar.

use crate::db::{new_id, now, Db};
use crate::gate::{self, Facts, Rule};
use crate::model::*;
use crate::provider::{self, Delta, Failure, Request, Stop};
use crate::secrets::SecretStore;
use crate::{context, err, files, tools, Error, Result};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Abaixo disto não vale começar uma resposta: ela sairia cortada.
const MIN_OUTPUT: i64 = 1500;
const MAX_TURNS: usize = 80;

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
    pub projects_dir: PathBuf,
    sink: Box<dyn EventSink>,
    running: Mutex<HashMap<String, CancellationToken>>,
    /// Uma escrita por vez em cada projeto, mesmo com tarefas paralelas.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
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
    pub parent_id: Option<String>,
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
            projects_dir,
            sink,
            running: Default::default(),
            locks: Default::default(),
            rt,
        };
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
                let mut d = self.projects_dir.join(slug);
                let mut n = 2;
                while d.exists() {
                    d = self.projects_dir.join(format!("{slug} {n}"));
                    n += 1;
                }
                d
            }
        };
        std::fs::create_dir_all(&dir)?;
        self.db.save_project(&id, name, instructions, &dir.to_string_lossy())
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
        let task = Task {
            id: new_id(),
            conversation_id: conv.id.clone(),
            project_id: project.id.clone(),
            parent_id: s.parent_id,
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
        let built = context::build(&self.db, &task, &root)?;
        self.db.add_task(&task, &context::system(&profile, &project))?;
        for m in &built.messages {
            self.db.add_step(&task.id, m)?;
        }
        self.db.add_message(&conv.id, &task.id, "user", text)?;
        self.db.add_message(&conv.id, &task.id, "assistant", "")?;
        let title = if conv.title.is_empty() { text.chars().take(48).collect() } else { conv.title };
        self.db.save_conversation(&conv.id, &project.id, &title, &profile.id)?;
        self.spawn(task.id.clone());
        self.db.task(&task.id)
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
            let (status, error, warning) = match end {
                End::Done(w) => ("done", None, w),
                End::Stopped => ("stopped", Some("Você parou esta tarefa.".to_string()), None),
                End::Budget(m) => ("paused_budget", Some(m), None),
                End::Failed(m) => ("failed", Some(m), None),
            };
            if let Ok(task) = me.db.set_task(&task_id, status, error.as_deref(), warning.as_deref()) {
                me.sink.emit(Event::Task { task });
            }
        });
    }

    fn lock_for(&self, project_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.locks.lock().unwrap().entry(project_id.into()).or_default().clone()
    }

    async fn run(&self, id: &str, cancel: CancellationToken) -> Result<End> {
        let task = self.db.task(id)?;
        let system = self.db.task_system(id)?;
        let root = self.root(&task.project_id)?;
        let profile = self.db.profile(&task.profile_id)?;
        let model = self.db.model(&task.model_id)?;
        let (prov, key) = self.access(&model)?;
        let defs = tools::defs();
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
            let spent = self.db.task(id)?.cost_usd;
            let limit = self.db.task(id)?.limit_usd;
            let max_tokens = match affordable(&model, limit - spent, provider::chars_of(&system, &msgs), last) {
                Some(n) => n,
                None => {
                    return Ok(End::Budget(format!(
                        "Cheguei perto do limite desta tarefa: US$ {spent:.4} de US$ {limit:.2}. O que já foi feito está salvo. Quer que eu continue?"
                    )))
                }
            };

            let before = shown.clone();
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
                        effort: &profile.effort,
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
                        let _one = lock.lock().await;
                        let mut env = tools::Env { db: &self.db, project_id: &task.project_id, root: &root, unread_base: &mut unread };
                        let (target, ok, detail, content) = match tools::run(&mut env, call) {
                            Ok(o) => (o.target, true, o.detail, o.content),
                            Err(Error(e)) => (tools::target_of(&call.input), false, e.clone(), e),
                        };
                        let action = self.db.add_action(id, &call.name, &target, ok, &detail)?;
                        self.sink.emit(Event::Action { action });
                        if ok && tools::changes_something(&call.name) {
                            self.sink.emit(Event::Memory { project_id: task.project_id.clone() });
                        }
                        results.push(CallResult { id: call.id.clone(), content, is_error: !ok });
                    }
                    self.push(id, &mut msgs, Msg::Results { results })?;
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
                    };
                    let verdict = gate::check(&facts);
                    // Depois do aviso de texto longo, um simples "ok" não entra na conversa.
                    if used_rules.contains(&Rule::LongTextInChat) && text.trim_end_matches(['.', '!']).eq_ignore_ascii_case("ok") {
                        shown = before.clone();
                        self.db.set_reply(id, &shown)?;
                        self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
                    }
                    let raw_msg = Msg::Assistant { text: text.clone(), calls: vec![], raw: reply.raw };
                    match verdict {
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
                        }
                        Some(Rule::ClaimedWithoutDoing) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            return Ok(End::Done(Some("A resposta fala em algo feito, mas o app não registrou nenhuma gravação nesta tarefa.".into())));
                        }
                        Some(Rule::MemoryBehind) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            return Ok(End::Done(Some("Os arquivos foram gravados, mas a memória do projeto não foi atualizada pelo modelo. O registro de tarefas guarda o que foi feito.".into())));
                        }
                        _ => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            return self.finish(&shown);
                        }
                    }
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

fn preparing(tool: &str) -> &'static str {
    match tool {
        "write_file" => "Escrevendo arquivo",
        "edit_file" => "Editando arquivo",
        "read_file" => "Lendo arquivo",
        "list_files" => "Olhando a pasta",
        "update_memory" => "Atualizando a memória",
        "save_records" => "Atualizando as fichas",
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
