//! Motor de tarefas. Cada pedido vira uma tarefa própria, separada do chat, então várias rodam
//! ao mesmo tempo e a conversa continua livre. Cada passo é salvo antes do próximo começar.

use crate::db::{new_id, now, Db};
use crate::gate::{self, Facts, Rule};
use crate::model::*;
use crate::provider::{self, Delta, Failure, Request, Stop};
use crate::secrets::SecretStore;
use crate::{context, emma, err, files, git, ledger, media, memory, mirror, plugins, scene, tools, truth, Error, Result};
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
/// Pasta das conversas soltas da área Chat, cada uma com os próprios arquivos.
const CHATS: &str = "Conversas soltas";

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
    /// Uma conversa solta virou workspace.
    Project { project: Project },
    /// Pede para a tela abrir o plug-in escondido e contar se ele funciona.
    PluginCheck { token: String, id: String },
    /// O mesmo com um app web do projeto. `name` é o endereço dele em `teste://`.
    AppCheck { token: String, name: String, path: String },
}

pub trait EventSink: Send + Sync {
    fn emit(&self, e: Event);
}

pub struct Engine {
    pub db: Db,
    pub secrets: Box<dyn SecretStore>,
    projects_dir: RwLock<PathBuf>,
    /// Plug-ins instalados, ao lado do banco, fora dos projetos.
    pub plugins_dir: PathBuf,
    sink: Box<dyn EventSink>,
    running: Mutex<HashMap<String, CancellationToken>>,
    /// Uma escrita por vez em cada projeto, mesmo com tarefas paralelas.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Recados para trabalhos rodando. Sem entrada, o trabalho já não aceita recado.
    notes: Mutex<HashMap<String, Vec<String>>>,
    mirror: Mutex<()>,
    /// Quem entra e quem sai da fila da área Code, uma decisão por vez.
    queue: Mutex<()>,
    /// App web aberto na prévia.
    pub site: Mutex<Option<crate::preview::Site>>,
    /// App web que o app está abrindo escondido para testar.
    pub trial: Mutex<Option<crate::preview::Site>>,
    /// Um teste por vez: o endereço é um só.
    trying: tokio::sync::Mutex<()>,
    /// Há uma tela aberta para conferir plug-ins? Sem ela, não adianta esperar.
    pub checker: std::sync::atomic::AtomicBool,
    checks: Mutex<HashMap<String, tokio::sync::oneshot::Sender<plugins::Check>>>,
    pub(crate) rt: tokio::runtime::Handle,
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
    /// Anexos já guardados na pasta do projeto.
    pub files: &'a [String],
    pub profile_id: &'a str,
}

/// Código curto de um trabalho, para o modelo citar.
pub fn short(id: &str) -> &str {
    id.get(id.len().saturating_sub(6)..).unwrap_or(id)
}

/// Manifesto opcional do start_work: caminhos relativos, sem repetir, que o ledger confere no fim.
fn expected_files(root: &Path, input: &serde_json::Value) -> Result<Vec<String>> {
    let Some(value) = input.get("expected_files") else {
        return Ok(vec![]);
    };
    let Some(items) = value.as_array() else {
        return err("O campo expected_files precisa ser uma lista de caminhos. Nada começou.");
    };

    let mut out: Vec<String> = Vec::new();
    for item in items {
        let Some(raw) = item.as_str().map(str::trim).filter(|v| !v.is_empty()) else {
            return err("Todo arquivo esperado precisa ser um caminho de texto. Nada começou.");
        };
        let path = tools::norm(raw);
        if mirror::is_mirror(&path) {
            return err(format!("\"{path}\" é escrito pelo app e não entra nos arquivos esperados. Nada começou."));
        }
        let resolved = files::resolve(root, &path)?;
        if resolved.is_dir() {
            return err(format!("\"{path}\" é uma pasta, não um arquivo esperado. Nada começou."));
        }
        if !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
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
        let plugins_dir = db_path.parent().map(|d| d.join("plugins")).unwrap_or_else(|| PathBuf::from("plugins"));
        let _ = plugins::ensure_seeded(&plugins_dir);
        let e = Engine {
            db,
            plugins_dir,
            secrets,
            projects_dir: RwLock::new(projects_dir.clone()),
            sink,
            running: Default::default(),
            locks: Default::default(),
            notes: Default::default(),
            mirror: Default::default(),
            queue: Default::default(),
            site: Default::default(),
            trial: Default::default(),
            trying: Default::default(),
            checker: Default::default(),
            checks: Default::default(),
            rt,
        };
        e.adopt(&projects_dir)?;
        Ok(Arc::new(e))
    }

    /// Abre a tela do plug-in de verdade, toca nos botões e devolve o que a Emma precisa saber.
    /// Gravar no disco não prova que a tela funciona.
    async fn check_plugin(&self, id: &str) -> (String, String) {
        const UNKNOWN: &str = "O app não conseguiu abrir a tela para testar agora. Não diga que testou: conte que falta ele abrir e conferir.";
        let token = new_id();
        let Some(c) = self.ask_screen(&token, Event::PluginCheck { token: token.clone(), id: id.into() }).await else { return ("tela não testada".into(), UNKNOWN.into()) };
        let _ = plugins::save_check(&self.plugins_dir, id, &c);
        let dead = if c.dead.is_empty() { String::new() } else {
            format!(" Estes botões não fizeram nada quando o app tocou neles: {}. Confira se é isso mesmo; se não for, corrija.", c.dead.join(", "))
        };
        if c.problems.is_empty() {
            (format!("tela testada, {} botões tocados{}", c.buttons, if c.dead.is_empty() { String::new() } else { format!(", {} sem efeito", c.dead.len()) }),
             format!("O app abriu a tela e tocou em {} botões, com dados de mentira, sem nenhum erro.{dead}", c.buttons))
        } else {
            (format!("a tela deu erro no teste: {}", c.problems.join("; ")),
             format!("O app abriu a tela e ela NÃO está funcionando: {}.{dead} Corrija com plugin_update, mandando a tela inteira, antes de responder. Não diga que está pronto enquanto o teste der erro.", c.problems.join("; ")))
        }
    }

    /// Pede para a tela abrir algo escondido e espera o que ela viu.
    async fn ask_screen(&self, token: &str, e: Event) -> Option<plugins::Check> {
        if !self.checker.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.checks.lock().unwrap().insert(token.into(), tx);
        self.sink.emit(e);
        let got = tokio::time::timeout(Duration::from_secs(20), rx).await;
        self.checks.lock().unwrap().remove(token);
        got.ok()?.ok()
    }

    pub fn plugin_checked(&self, token: &str, c: Option<plugins::Check>) {
        if let (Some(tx), Some(c)) = (self.checks.lock().unwrap().remove(token), c) {
            let _ = tx.send(c);
        }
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

    /// Uma conversa da área Chat: pasta própria, para o que ela entregar sair inteiro e sozinho.
    pub fn create_chat(&self, title: &str) -> Result<(Project, Conversation)> {
        let first = title.lines().find(|l| !l.trim().is_empty()).unwrap_or("Conversa");
        let name: String = first.trim().chars().take(48).collect();
        let dir = free_dir(&self.projects_dir.read().unwrap().join(CHATS), &mirror::safe_name(&name));
        std::fs::create_dir_all(&dir)?;
        let Some(profile) = self.db.profiles()?.into_iter().next() else { return err("Nenhuma especialidade cadastrada.") };
        let p = self.db.save_project(&new_id(), &name, "", &dir.to_string_lossy())?;
        let p = self.db.set_project_kind(&p.id, "chat")?;
        let c = self.db.save_conversation(&new_id(), &p.id, &name, &profile.id)?;
        Ok((p, c))
    }

    /// A conversa solta vira workspace, com tudo que já tem.
    fn promote(&self, project_id: &str, name: &str, instructions: &str, kind: &str) -> Result<Project> {
        let p = self.db.project(project_id)?;
        if p.kind != "chat" {
            return err("Esta conversa já é de um workspace.");
        }
        let _one = self.mirror.lock().unwrap_or_else(|e| e.into_inner());
        let from = PathBuf::from(&p.folder);
        let mut folder = p.folder.clone();
        // Com trabalho aberto a pasta fica onde está: mudar no meio perderia o que ele grava.
        if self.db.open_works(project_id)?.is_empty() {
            let to = free_dir(&self.projects_dir.read().unwrap(), &mirror::safe_name(name));
            std::fs::rename(&from, &to)?;
            folder = to.to_string_lossy().into();
        }
        self.db.save_project(project_id, name, instructions, &folder)?;
        self.db.set_project_kind(project_id, kind)
    }

    /// Passa um projeto de Projetos para o Code ou de volta. Pasta, conversas e memória vão junto, e o
    /// que está rodando termina do jeito que começou.
    pub fn move_project(&self, project_id: &str, kind: &str) -> Result<Project> {
        if !matches!(kind, "projeto" | "code") {
            return err("Um projeto é de Projetos ou do Code.");
        }
        if self.db.project(project_id)?.kind == "chat" {
            return err("Esta conversa ainda não é um projeto.");
        }
        let p = self.db.set_project_kind(project_id, kind)?;
        self.sync(project_id)?;
        Ok(p)
    }

    /// Pasta geral dos workspaces e as pastas dela que ainda não são projeto. Vincular é escolha da pessoa.
    pub fn workspaces(&self) -> Result<serde_json::Value> {
        let root = self.projects_dir.read().unwrap().clone();
        let used: HashSet<PathBuf> = self.db.projects()?.iter().map(|p| PathBuf::from(&p.folder)).collect();
        let mut loose = vec![];
        for d in std::fs::read_dir(&root)?.flatten().filter(|d| d.path().is_dir()) {
            let name = d.file_name().to_string_lossy().to_string();
            if !name.starts_with('.') && name != CHATS && !used.contains(&d.path()) {
                loose.push(serde_json::json!({"name": name, "path": d.path().to_string_lossy()}));
            }
        }
        loose.sort_by_key(|v| v["name"].as_str().unwrap_or("").to_lowercase());
        Ok(serde_json::json!({"root": root.to_string_lossy(), "loose": loose}))
    }

    /// Traz de volta os projetos que estão na pasta e este banco nunca viu.
    fn adopt(&self, dir: &Path) -> Result<usize> {
        memory::sync_file(&self.db, dir)?;
        let mut n = 0;
        let inside = |d: &Path| std::fs::read_dir(d).map(|r| r.flatten().map(|d| d.path()).filter(|d| d.is_dir()).collect::<Vec<_>>()).unwrap_or_default();
        for d in inside(dir).into_iter().chain(inside(&dir.join(CHATS))) {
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
            let base = if from.starts_with(old.join(CHATS)) { dir.join(CHATS) } else { dir.into() };
            let to = free_dir(&base, &mirror::safe_name(&p.name));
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
        memory::sync_file(&self.db, &self.projects_dir.read().unwrap())?;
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
        let text = &media::mark(s.text, s.files);
        if text.is_empty() {
            return err("Escreva uma mensagem.");
        }
        let conv = self.db.conversation(s.conversation_id)?;
        let project = self.db.project(&conv.project_id)?;
        let root = self.root(&project.id)?;
        let profile = self.db.profile(s.profile_id)?;
        let Some(model_id) = emma::resolve(&self.db, &profile)?.0 else {
            return err("Escolha um modelo para a Emma em Configurações, Personalidade, Avançado.");
        };
        self.access(&self.db.model(&model_id)?)?;
        self.sync(&project.id)?;
        let area = area_of(&project);
        if area == "code" {
            // O ponto de partida entra antes, para a primeira mudança já aparecer como diferença.
            self.git(&project.id, git::ensure)?;
        }
        let task = Task {
            id: new_id(),
            conversation_id: conv.id.clone(),
            project_id: project.id.clone(),
            parent_id: None,
            profile_id: profile.id.clone(),
            model_id,
            request: text.into(),
            area: area.into(),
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
        let first = match s.text.trim() {
            "" => s.files[0].rsplit('/').next().unwrap_or(""),
            t => t,
        };
        let title = if conv.title.is_empty() { first.chars().take(48).collect() } else { conv.title };
        self.db.save_conversation(&conv.id, &project.id, &title, &profile.id)?;
        self.spawn(task.id.clone());
        self.db.task(&task.id)
    }

    fn add(&self, task: &Task, profile: &Profile, project: &Project, root: &Path) -> Result<()> {
        self.db.add_task(task, &context::system(&emma::personality(&self.db)?, profile, project, task.parent_id.is_none(), &task.area))?;
        // O que está na fila lê o projeto só quando começar, já com o que o pedido anterior mudou.
        if task.status == "queued" { Ok(()) } else { self.brief(task, root) }
    }

    /// O que está ligado no app agora, para ela falar do que ele tem de verdade.
    fn state_now(&self) -> Result<String> {
        let v = crate::voice::state(self)?;
        let who = |k: &str, can: &str| v[k]["name"].as_str().filter(|_| v[can] == true).map(String::from);
        let voice = match (who("listening", "can_hear"), who("using", "can_speak")) {
            (Some(h), Some(s)) => format!("ligada, ouve por {h} e fala por {s}"),
            (Some(h), None) => format!("só ouve, por {h}; para falar, ele escolhe a voz em Configurações, Voz"),
            (None, Some(s)) => format!("só fala, por {s}; para ouvir, ele escolhe quem ouve em Configurações, Voz"),
            _ => "desligada até ele cadastrar um serviço de voz em Configurações, Voz".into(),
        };
        let on: Vec<_> = plugins::list(&self.plugins_dir)?.into_iter().filter(|p| p.enabled).map(|p| format!("{} ({})", p.manifest.name, p.manifest.id)).collect();
        Ok(format!("App: Lumna {} no {}\nVoz: {voice}\nPlug-ins acesos: {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, if on.is_empty() { "nenhum".into() } else { on.join(", ") }))
    }

    /// A tela de um plug-in falando com ela. Cada plug-in tem a própria conversa no Chat,
    /// com histórico, memória e ferramentas, como qualquer outra.
    pub fn plugin_ask(self: &Arc<Self>, id: &str, text: &str, about: &str, spoken: bool) -> Result<Task> {
        let p = plugins::allowed(&self.plugins_dir, id, "emma")?;
        let key = format!("plugin_chat_{id}");
        let old = self.db.setting(&key)?.and_then(|c| self.db.conversation(&c).ok()).and_then(|c| Some((self.db.project(&c.project_id).ok()?, c)));
        let (project, conv) = match old {
            Some(x) => x,
            None => {
                let x = self.create_chat(&p.manifest.name)?;
                self.db.set_setting(&key, &x.1.id)?;
                x
            }
        };
        if self.db.tasks(&project.id, 20)?.iter().any(|t| t.conversation_id == conv.id && t.parent_id.is_none() && t.status == "running") {
            return err("A Emma ainda está respondendo a mensagem anterior.");
        }
        // Virou projeto: as instruções passam a ser as dele.
        if project.kind == "chat" {
            let mut how = format!("Ele fala com você pela tela do plug-in \"{}\", não pelo chat.", p.manifest.name);
            if spoken {
                how.push_str(" É uma conversa falada: a sua resposta sai em voz alta. Responda como numa ligação, em uma a três frases curtas, sem lista, marcação, link nem emoji. Só se alongue se ele pedir. O que ele diz vem de transcrição e pode ter palavra trocada: siga pelo sentido.");
            }
            let about: String = about.trim().chars().take(4000).collect();
            if !about.is_empty() {
                how.push_str(&format!("\n\nO que a tela diz sobre esta conversa:\n{about}"));
            }
            if how != project.instructions {
                self.db.save_project(&project.id, &project.name, &how, &project.folder)?;
            }
        }
        self.start(Start { conversation_id: &conv.id, text, files: &[], profile_id: &conv.profile_id })
    }

    /// Monta e guarda o que o modelo recebe no começo da tarefa.
    fn brief(&self, task: &Task, root: &Path) -> Result<()> {
        let mut built = context::build(&self.db, task, root, &self.state_now()?)?;
        for m in &mut built.messages {
            if let Msg::User { blocks, .. } = m {
                for b in blocks {
                    *b = self.hide_keys(std::mem::take(b))?;
                }
            }
        }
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
    fn start_work(self: &Arc<Self>, parent: &Task, title: &str, brief: &str, skill: &str, expected_files: &[String]) -> Result<(bool, String)> {
        let mut request = format!("{}\n\n{}", title.trim(), brief.trim());
        if !expected_files.is_empty() {
            request.push_str("\n\n[Arquivos esperados]");
            for path in expected_files {
                request.push_str(&format!("\n- {path}"));
            }
        }
        let task = Task {
            id: new_id(),
            parent_id: Some(parent.id.clone()),
            request,
            limit_usd: self.db.task_limit(),
            cost_usd: 0.0,
            created_at: now(),
            ..parent.clone()
        };
        let _one = self.queue.lock().unwrap();
        // A conversa pode ter virado projeto nesta mesma resposta: o trabalho já nasce na área nova.
        let project = self.db.project(&task.project_id)?;
        let task = Task { area: area_of(&project).into(), ..task };
        if task.area == "code" {
            self.git(&project.id, git::ensure)?;
        }
        let wait = self.must_wait(&task)?;
        let (profile, model_id) = self.skill_for(&task, skill)?;
        let task = Task { status: if wait { "queued" } else { "running" }.into(), profile_id: profile.id.clone(), model_id, ..task };
        self.add(&task, &profile, &project, &self.root(&project.id)?)?;
        self.db.add_message(&task.conversation_id, &task.id, "work", "")?;
        self.sink.emit(Event::Task { task: task.clone() });
        if !wait {
            self.spawn(task.id);
        }
        Ok((wait, if emma::auto(&profile) { String::new() } else { profile.name }))
    }

    /// As especialidades que ela pode escolher para um trabalho. Vazio quando a pessoa fixou uma.
    fn skills(&self, now: &Profile) -> Result<Vec<String>> {
        if !emma::auto(now) {
            return Ok(vec![]);
        }
        Ok(self.db.profiles()?.into_iter().filter(|p| !emma::auto(p)).map(|p| p.name).collect())
    }

    /// A especialidade e o modelo de um trabalho: a que ela escolheu, a de código no Code, ou a da conversa.
    fn skill_for(&self, task: &Task, name: &str) -> Result<(Profile, String)> {
        let now = self.db.profile(&task.profile_id)?;
        if emma::auto(&now) {
            let all = self.db.profiles()?;
            let same = |p: &&Profile| !emma::auto(p) && p.name.trim().to_lowercase() == name.trim().to_lowercase();
            if let Some(p) = all.iter().find(same).or(all.iter().find(|p| task.area == "code" && p.key == "code")) {
                // Modelo dela sem chave não derruba o trabalho: fica o da conversa.
                let own = emma::resolve(&self.db, p)?.0.filter(|m| self.db.model(m).and_then(|m| self.access(&m)).is_ok());
                return Ok((p.clone(), own.unwrap_or(task.model_id.clone())));
            }
        }
        Ok((now, task.model_id.clone()))
    }

    /// Ela prometeu e não começou, nem depois do aviso: o app abre o trabalho com o que foi combinado.
    fn start_promised(self: &Arc<Self>, task: &Task, said: &str) -> Result<()> {
        let asked = task.request.lines().next().unwrap_or("").trim();
        let title = if asked.chars().count() > 12 { memory::clip(asked, 60) } else { "Fazer o combinado".into() };
        let brief = format!("Ele disse: {}{}\n\nFaça agora, por inteiro, o que ele pediu e vocês combinaram, e só isso: se ele quer ir aos poucos, entregue esta parte e deixe as próximas para combinar. Use a conversa para os detalhes.", task.request.trim(), if said.trim().is_empty() { String::new() } else { format!("\n\nVocê respondeu: {}", said.trim()) });
        let (wait, _) = self.start_work(task, &title, &brief, "", &[])?;
        let detail = if wait { "Entrou na fila: começa quando o pedido anterior terminar" } else { "Ela prometeu e não começou, então o app começou por ela" };
        let action = self.db.add_action(&task.id, "start_work", &title, true, detail)?;
        self.sink.emit(Event::Action { action });
        Ok(())
    }

    /// Ele pediu um projeto e ela não fez, nem depois do aviso: o app transforma a conversa por ela.
    fn make_promised(&self, task: &Task) -> Result<()> {
        let p = self.db.project(&task.project_id)?;
        let kind = if task.request.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "code") { "code" } else { "projeto" };
        let p = self.promote(&p.id, &p.name, &p.instructions, kind)?;
        let action = self.db.add_action(&task.id, "make_workspace", &p.name, true, "Você pediu e ela não fez, então o app transformou por ela")?;
        self.sink.emit(Event::Action { action });
        self.sink.emit(Event::Project { project: p });
        Ok(())
    }

    /// Executa as ferramentas que só existem na conversa. Devolve (alvo, detalhe).
    fn front_tool(self: &Arc<Self>, task: &Task, call: &Call, shown: &mut String) -> Result<(String, String)> {
        let get = |k: &str| call.input[k].as_str().map(str::trim).filter(|v| !v.is_empty()).ok_or_else(|| Error(format!("Falta o campo {k}.")));
        // Quem já falou no texto da resposta não precisa repetir aqui.
        let say = match get("say") {
            Err(_) if !shown.trim().is_empty() => "",
            r => r?,
        };
        if matches!(call.name.as_str(), "start_work" | "adjust_work") && (gate::claims_work(say) || truth::did(say).is_some_and(|v| !truth::KEPT.contains(&v.as_str()))) {
            return err("O campo say diz que algo já foi feito, mas o trabalho ainda vai começar. Reescreva e chame de novo. Nada começou.");
        }
        let out = if call.name == "start_work" {
            let (title, brief) = (get("title")?, get("brief")?);
            let works = self.db.actions(&task.id)?.iter().filter(|a| a.ok && a.tool == "start_work").count();
            let max = if self.db.project(&task.project_id)?.kind == "chat" { 1 } else { MAX_WORKS };
            if works >= max {
                return err(format!("Nesta área cada mensagem abre até {max} trabalho(s). Junte o resto em um deles ou use adjust_work."));
            }
            let expected_files = expected_files(&self.root(&task.project_id)?, &call.input)?;
            self.speak(&task.id, shown, say)?;
            let (wait, skill) = self.start_work(task, title, brief, call.input["specialty"].as_str().unwrap_or(""), &expected_files)?;
            let how = if wait { "Entrou na fila: começa quando o pedido anterior terminar" } else { "Começou em segundo plano" };
            (title.to_string(), if skill.is_empty() { how.to_string() } else { format!("{how}. Especialidade: {skill}") })
        } else if call.name == "make_workspace" {
            let kind = if call.input["code"] == true { "code" } else { "projeto" };
            let p = self.promote(&task.project_id, get("name")?, get("instructions")?, kind)?;
            self.speak(&task.id, shown, say)?;
            self.sink.emit(Event::Project { project: p.clone() });
            (p.name, "A conversa virou projeto".into())
        } else if call.name == "send_to_code" {
            let mut p = tools::workspace(&self.db, get("workspace")?)?;
            let prompt = get("prompt")?;
            if call.input["code"] == true && p.kind != "code" {
                p = self.move_project(&p.id, "code")?;
                self.sink.emit(Event::Project { project: p.clone() });
            }
            let place = if p.kind == "code" { "o Code" } else { "Projetos" };
            let profile = self.db.profiles()?.into_iter().find(|p| p.key == "code").map_or(task.profile_id.clone(), |p| p.id);
            let c = self.db.save_conversation(&new_id(), &p.id, "", &profile)?;
            // O que ele anexou neste pedido vai junto.
            let sent = media::send(&self.root(&task.project_id)?, &self.root(&p.id)?, &media::paths(&task.request))
                .and_then(|files| self.start(Start { conversation_id: &c.id, text: prompt, files: &files, profile_id: &profile }));
            let sent = match sent {
                Ok(t) => t,
                Err(e) => {
                    self.db.soft_delete("conversations", &c.id)?;
                    return Err(e);
                }
            };
            self.sink.emit(Event::Task { task: sent });
            self.speak(&task.id, shown, say)?;
            (p.name, format!("Pedido enviado para {place}: {}", memory::clip(prompt, 160)))
        } else if call.name != "adjust_work" {
            let code = get("work")?;
            let all = self.db.tasks(&task.project_id, 60)?;
            let Some(w) = all.iter().find(|w| w.parent_id.is_some() && short(&w.id) == code) else {
                return err(format!("Não existe o trabalho {code}. Use o código que está no contexto."));
            };
            let detail = if call.name == "pause_work" {
                if !matches!(w.status.as_str(), "running" | "queued") {
                    return err(format!("O trabalho {code} não está rodando nem na fila."));
                }
                self.stop(&w.id);
                "Pausado: o que já foi gravado fica"
            } else {
                if w.status == "paused_budget" {
                    return err("Este trabalho parou no limite de gasto. Só ele pode liberar mais, pelo botão Continuar do cartão.");
                }
                if self.resume(&w.id, 0.0)?.status == "queued" { "Voltou para a fila" } else { "Retomado" }
            };
            self.speak(&task.id, shown, say)?;
            (w.request.lines().next().unwrap_or("").to_string(), detail.to_string())
        } else {
            let (code, note) = (get("work")?, media::mark(get("note")?, &media::paths(&task.request)));
            let running = self.db.open_works(&task.project_id)?;
            let Some(w) = running.iter().find(|w| short(&w.id) == code) else {
                return err(format!("O trabalho {code} não está rodando. Se ainda for preciso, comece outro com start_work."));
            };
            match self.notes.lock().unwrap().get_mut(&w.id) {
                _ if w.status == "queued" => self.db.set_request(&w.id, &format!("{}\n\nDepois ele acrescentou: {note}", w.request))?,
                Some(n) => n.push(note.clone()),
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
        if matches!(t.status.as_str(), "running" | "queued" | "done") {
            return err("Esta tarefa não está parada.");
        }
        if !(0.0..=1000.0).contains(&extra_usd) {
            return err("Valor de limite inválido.");
        }
        self.access(&self.db.model(&t.model_id)?)?;
        if extra_usd > 0.0 {
            self.db.raise_limit(task_id, extra_usd)?;
        }
        let _one = self.queue.lock().unwrap();
        let wait = t.parent_id.is_some() && self.must_wait(&t)?;
        let t = self.db.set_task(task_id, if wait { "queued" } else { "running" }, None, None)?;
        self.sink.emit(Event::Task { task: t.clone() });
        if !wait {
            self.launch(&t)?;
        }
        Ok(t)
    }

    /// No Code cada pedido espera o anterior da mesma conversa. Os trabalhos do mesmo pedido rodam
    /// juntos, e cada conversa do projeto tem a própria fila.
    fn must_wait(&self, t: &Task) -> Result<bool> {
        Ok(t.area == "code" && self.db.open_works(&t.project_id)?.iter().any(|w| w.conversation_id == t.conversation_id && w.parent_id != t.parent_id))
    }

    /// Começa ou recomeça uma tarefa que já está no banco.
    fn launch(self: &Arc<Self>, t: &Task) -> Result<()> {
        if self.db.steps(&t.id)?.is_empty() {
            self.brief(t, &self.root(&t.project_id)?)?;
        }
        self.spawn(t.id.clone());
        Ok(())
    }

    /// Quando o último trabalho de um pedido acaba, começa o próximo pedido da fila da conversa.
    fn advance(self: &Arc<Self>, project_id: &str, conversation_id: &str) -> Result<()> {
        let _one = self.queue.lock().unwrap();
        let mut open = self.db.open_works(project_id)?;
        open.retain(|w| w.conversation_id == conversation_id);
        if open.iter().any(|w| w.status == "running") {
            return Ok(());
        }
        let Some(next) = open.first().map(|w| w.parent_id.clone()) else { return Ok(()) };
        for w in open.iter().filter(|w| w.parent_id == next) {
            let t = self.db.set_task(&w.id, "running", None, None)?;
            self.sink.emit(Event::Task { task: t.clone() });
            if let Err(e) = self.launch(&t) {
                let task = self.db.set_task(&w.id, "failed", Some(&e.0), None)?;
                self.sink.emit(Event::Task { task });
            }
        }
        Ok(())
    }

    pub fn stop(&self, task_id: &str) {
        let _one = self.queue.lock().unwrap();
        if self.db.task(task_id).is_ok_and(|t| t.status == "queued") {
            if let Ok(task) = self.db.set_task(task_id, "stopped", Some("Saiu da fila antes de começar."), None) {
                self.sink.emit(Event::Task { task });
            }
        }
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
                let _ = me.db.set_task_tools(&task_id, None);
                me.save_version(&task_id);
                // O aviso de pronto entra no fim da conversa, na hora em que ficou pronto.
                if let (Ok(t), Ok(m)) = (me.db.task(&task_id), me.db.reply(&task_id)) {
                    if t.parent_id.is_some() && !m.text.trim().is_empty() {
                        let _ = me.db.add_message(&t.conversation_id, &t.id, "assistant", &m.text);
                    }
                }
            }
            if let Ok(task) = me.db.set_task(&task_id, status, error.as_deref(), warning.as_deref()) {
                let _ = me.sync(&task.project_id);
                me.sink.emit(Event::Task { task: task.clone() });
                let _ = me.advance(&task.project_id, &task.conversation_id);
            }
        });
    }

    /// Uma operação de git por vez, sem cruzar com a sincronização da pasta.
    pub fn git<T>(&self, project_id: &str, f: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
        let _one = self.mirror.lock().unwrap_or_else(|e| e.into_inner());
        f(&self.root(project_id)?)
    }

    fn git_secret_id(project_id: &str) -> String {
        format!("git:{project_id}")
    }

    /// Token novo entra no cofre só depois que o remoto aceita; campo vazio mantém o guardado.
    pub fn git_credential(&self, project_id: &str, username: &str, token: &str) -> Result<git::Credential> {
        let token = if token.trim().is_empty() {
            self.secrets.get(&Self::git_secret_id(project_id))?.unwrap_or_default()
        } else {
            token.trim().to_string()
        };
        Ok(git::Credential { username: username.trim().to_string(), token })
    }

    pub fn git_save_token(&self, project_id: &str, token: &str) -> Result<()> {
        if !token.trim().is_empty() {
            self.secrets.set(&Self::git_secret_id(project_id), token.trim())?;
        }
        Ok(())
    }

    pub fn git_has_token(&self, project_id: &str) -> bool {
        self.secrets.get(&Self::git_secret_id(project_id)).is_ok_and(|t| t.is_some_and(|v| !v.is_empty()))
    }

    pub fn git_forget_token(&self, project_id: &str) -> Result<()> {
        self.secrets.delete(&Self::git_secret_id(project_id))
    }

    /// Clona um repositório e já entrega como projeto, com o token no cofre e a pasta sincronizada.
    pub fn clone_project(&self, name: &str, url: &str, branch: &str, username: &str, token: &str, kind: &str) -> Result<Project> {
        let name = if name.trim().is_empty() {
            url.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("projeto").trim_end_matches(".git").to_string()
        } else {
            name.trim().to_string()
        };
        if name.is_empty() {
            return err("Dê um nome ao projeto.");
        }
        let id = new_id();
        let dir = free_dir(&self.projects_dir.read().unwrap(), &mirror::safe_name(&name));
        let cred = git::Credential { username: username.trim().to_string(), token: token.trim().to_string() };
        let made = (|| -> Result<Project> {
            git::clone(url, &dir, branch, &cred)?;
            if let Some(s) = mirror::read_snapshot(&dir)? {
                if !self.db.project_known(&s.project.id)? {
                    let p = mirror::restore(&self.db, s, &dir, false)?;
                    if !token.trim().is_empty() {
                        self.secrets.set(&Self::git_secret_id(&p.id), token.trim())?;
                    }
                    return Ok(p);
                }
            }
            let p = self.db.save_project(&id, &name, "", &dir.to_string_lossy())?;
            let p = if matches!(kind, "projeto" | "code") { self.db.set_project_kind(&p.id, kind)? } else { p };
            if !token.trim().is_empty() {
                self.secrets.set(&Self::git_secret_id(&p.id), token.trim())?;
            }
            self.sync(&p.id)?;
            Ok(p)
        })();
        if made.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = self.secrets.delete(&Self::git_secret_id(&id));
        }
        made
    }

    /// Fecha o trabalho com um commit do que ele gravou. Falha de git aparece no registro.
    fn save_version(&self, task_id: &str) {
        let done = (|| -> Result<Option<Action>> {
            let t = self.db.task(task_id)?;
            let paths: std::collections::BTreeSet<String> = self.db.actions(task_id)?.iter()
                .filter(|a| a.ok && tools::is_write(&a.tool)).map(|a| tools::norm(&a.target)).collect();
            let root = self.root(&t.project_id)?;
            if paths.is_empty() || !(t.area == "code" || git::ours(&root)) {
                return Ok(None);
            }
            let paths: Vec<_> = paths.into_iter().collect();
            let text = self.db.reply(task_id)?.text;
            let made = self.git(&t.project_id, |r| {
                git::ensure(r)?;
                let Some(c) = git::commit(r, Some(&paths), &t.request, &text)? else { return Ok(None) };
                let d = git::diff(r, &c.id)?;
                let sum = |f: fn(&git::Change) -> usize| d.iter().map(f).sum::<usize>();
                Ok(Some((c.id, format!("{} arquivo(s), +{} -{}", d.len(), sum(|c| c.added), sum(|c| c.removed)))))
            });
            Ok(match made {
                Ok(None) => None,
                Ok(Some((id, detail))) => Some(self.db.add_action(task_id, "commit", &id, true, &detail)?),
                Err(Error(e)) => Some(self.db.add_action(task_id, "commit", "", false, &e)?),
            })
        })();
        if let Ok(Some(action)) = done {
            self.sink.emit(Event::Action { action });
        }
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
        // O esforço escolhido vai para o trabalho. Na conversa vale a rapidez, mas quem coordena um projeto
        // precisa pensar o bastante para agir, e não só responder.
        let chosen = emma::work_effort(&self.db, &profile)?;
        let effort = if front && (task.area == "chat" || chosen == "low") { "low" } else if front { "medium" } else { chosen.as_str() };
        let model = self.db.model(&task.model_id)?;
        let (prov, key) = self.access(&model)?;
        let project = self.db.project(&task.project_id)?;
        let mem = memory::key(&task.project_id, &task.area);
        let kept = self.db.task_tools(id)?.and_then(|t| serde_json::from_str(&t).ok());
        let defs: Vec<tools::ToolDef> = match kept {
            Some(d) => d,
            None => {
                let installed = plugins::list(&self.plugins_dir).unwrap_or_default();
                let d = tools::defs(front, &task.area, project.closed, &self.skills(&profile)?, &installed);
                self.db.set_task_tools(id, Some(&serde_json::to_string(&d)?))?;
                d
            }
        };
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
                        media: vec![],
                    })
                    .collect();
                self.push(id, &mut msgs, Msg::Results { results })?;
            } else {
                return self.finish(&shown);
            }
        }

        let ledger_before = ledger::photo(&root);
        let resumed = msgs.iter().any(|m| matches!(m, Msg::Results { .. }));
        let agreed = front && self.agreed(&task)?;
        let last_work = if front { self.last_work(&task)? } else { None };
        // Quantas vezes cada regra já devolveu a resposta.
        let mut used_rules: HashMap<Rule, u8> = HashMap::new();
        // Como as telas estavam quando o app abriu o que ela fez, e se o defeito já voltou para ela.
        let (mut tried, mut told) = (0, false);
        // História que ela colou na conversa e o app gravou.
        let mut saved: Option<String> = None;
        let mut cuts = 0;
        let mut blank = false;
        // (caracteres enviados, tokens de entrada) da última volta, para prever o custo da próxima.
        let mut last: Option<(usize, i64)> = None;

        // Imagens e PDFs já lidos do disco nesta tarefa, e os que não abriram.
        let (mut open, mut failed) = (HashMap::new(), HashSet::new());

        // Já foi avisada de que prometeu sem começar.
        let mut promised = false;
        // Voltas dadas para desenvolver diálogo corrido, gravações até a última e se a memória já estava em dia.
        let (mut scenes, mut writes, mut mem_done) = (0, 0, false);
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

            for p in msgs.iter().flat_map(media_of) {
                if open.contains_key(p) || failed.contains(p) {
                    continue;
                }
                let (dir, path) = (root.clone(), p.clone());
                match self.rt.spawn_blocking(move || media::load(&dir, &path, media::SIDE)).await {
                    Ok(Ok(m)) => { open.insert(p.clone(), m); }
                    _ => { failed.insert(p.clone()); }
                }
            }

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
                        media: &open,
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
                        "O modelo recusou este pedido pelas regras do provedor{}. Você pode reformular ou trocar o modelo da especialidade.",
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
                        if tools::manages(&call.name) && front {
                            let (target, ok, detail) = match self.front_tool(&task, call, &mut shown) {
                                Ok((t, d)) => (t, true, d),
                                Err(Error(e)) => (call.input["title"].as_str().or(call.input["workspace"].as_str()).unwrap_or("").to_string(), false, e),
                            };
                            let action = self.db.add_action(id, &call.name, &target, ok, &detail)?;
                            self.sink.emit(Event::Action { action });
                            results.push(CallResult { id: call.id.clone(), content: detail, is_error: !ok, media: vec![] });
                            continue;
                        }
                        let _one = lock.lock().await;
                        let mut env = tools::Env { db: &self.db, project_id: &task.project_id, conversation_id: &task.conversation_id, memory: &mem, root: &root, plugins: &self.plugins_dir, unread_base: &mut unread };
                        let (target, ok, mut detail, mut content) = match if !defs.iter().any(|d| d.name == call.name) && !(front && tools::is_write(&call.name)) { err(format!("A ferramenta {} não existe nesta área.", call.name)) } else if front && tools::is_write(&call.name) { err("Na conversa, arquivos são gravados com start_work. Nada foi gravado.") } else { tools::run(&mut env, call) } {
                            Ok(o) => (o.target, true, o.detail, o.content),
                            Err(Error(e)) => (tools::target_of(&call.input), false, e.clone(), e),
                        };
                        if ok && matches!(call.name.as_str(), "plugin_create" | "plugin_update") {
                            self.activity(id, "Abrindo o plug-in para testar os botões");
                            let (short, long) = self.check_plugin(&target).await;
                            detail = format!("{detail}; {short}");
                            content = format!("{content}\n\n{long}");
                        }
                        let action = self.db.add_action(id, &call.name, &target, ok, &detail)?;
                        self.sink.emit(Event::Action { action });
                        if ok && tools::changes_something(&call.name) {
                            self.sink.emit(Event::Memory { project_id: task.project_id.clone() });
                        }
                        let seen = if ok && call.name == "read_file" && media::is(&root, &target) { vec![target] } else { vec![] };
                        results.push(CallResult { id: call.id.clone(), content: self.hide_keys(content)?, is_error: !ok, media: seen });
                    }
                    let spoke = results.iter().all(|r| !r.is_error)
                        && reply.calls.iter().any(|c| tools::manages(&c.name))
                        && reply.calls.iter().all(|c| tools::manages(&c.name) || matches!(c.name.as_str(), "update_memory" | "save_records"));
                    self.push(id, &mut msgs, Msg::Results { results })?;
                    // Já respondeu e o trabalho está rodando: a conversa fica livre sem outra volta ao modelo.
                    // Só virou projeto e ficou devendo o trabalho: mais uma volta, para ela começar já.
                    let owes = !reply.calls.iter().any(|c| tools::manages(&c.name) && c.name != "make_workspace") && gate::plans_work(&task.request, &shown);
                    if front && spoke && !owes {
                        // O say já foi conferido em parte, mas o texto da resposta também pode
                        // anunciar pronto antes de qualquer recibo. Não libera a conversa assim.
                        let acts = self.db.actions(id)?;
                        let seen = ledger::Seen {
                            root: &root, plugins: &self.plugins_dir, request: &task.request, actions: &acts, before: &ledger_before, after: ledger::snapshot(&root),
                            front, past_writes: self.db.has_writes(&task.project_id)?, resumed, last_work,
                        };
                        let unverified = seen.unverified(&shown);
                        if unverified.is_empty() {
                            return self.finish(&shown);
                        }
                        if again(&mut used_rules, Rule::UnverifiedClaim) {
                            self.push(id, &mut msgs, Msg::user(ledger::nudge(&unverified)))?;
                            self.show(id, &mut shown, before)?;
                            self.activity(id, "Conferindo se foi feito mesmo");
                            continue;
                        }
                        let true_part = truth::without(&shown, |s| !seen.unverified(s).is_empty());
                        self.show(id, &mut shown, true_part)?;
                        return Ok(End::Done(Some(format!("O app tirou da resposta o que não aconteceu: {}.", unverified.join("; ")))));
                    }
                }
                Stop::End => {
                    if !front {
                        self.try_app(id, &root, &ledger_before, resumed, &mut tried).await?;
                    }
                    let acts = self.db.actions(id)?;
                    let ok: Vec<_> = acts.iter().filter(|a| a.ok).collect();
                    let last_write = ok.iter().rposition(|a| tools::is_write(&a.tool));
                    let last_mem = ok.iter().rposition(|a| a.tool == "update_memory");
                    // A cópia deixa a fala dela livre para ser trocada logo abaixo.
                    let said = if front && !promised { shown.clone() } else { text.clone() };
                    let past_writes = self.db.has_writes(&task.project_id)?;
                    let seen = ledger::Seen {
                        root: &root, plugins: &self.plugins_dir, request: &task.request, actions: &acts, before: &ledger_before, after: ledger::snapshot(&root),
                        front, past_writes, resumed, last_work,
                    };
                    let mut unverified = seen.unverified(&said);
                    // Entregar quebrado volta para ela uma vez mesmo quando ela conta que está quebrado.
                    let broken = if front { vec![] } else { seen.broken() };
                    if !broken.is_empty() && (!std::mem::replace(&mut told, true) || !truth::admits(&said)) {
                        unverified.extend(broken.iter().cloned());
                    }
                    let acted = seen.acted();
                    let started = ok.iter().any(|a| tools::manages(&a.tool) && a.tool != "make_workspace");
                    let hands = agreed || truth::needs_hands(&task.request);
                    // História colada na conversa: o app grava por ela, sem esperar que ela resolva gravar.
                    if !acted && !started && truth::pasted(&task.request, &text) == Some("texto") {
                        let path = self.save_pasted(&task, &root, &text).await?;
                        self.push(id, &mut msgs, Msg::Assistant { text: text.clone(), calls: vec![], raw: reply.raw })?;
                        self.push(id, &mut msgs, Msg::user(format!("[Conferência do app] Você mandou o texto na conversa, e ele pediu arquivo. O app gravou o seu texto em {path}. Atualize as fichas e a memória com save_records e update_memory e responda a ele em uma ou duas frases, dizendo onde está, sem repetir o texto.")))?;
                        saved = Some(path);
                        self.show(id, &mut shown, before)?;
                        self.activity(id, "Guardando o texto no projeto");
                        continue;
                    }
                    if let (Some(path), Some("texto")) = (&saved, truth::pasted(&task.request, &text)) {
                        self.push(id, &mut msgs, Msg::Assistant { text: text.clone(), calls: vec![], raw: reply.raw })?;
                        self.show(id, &mut shown, before)?;
                        return Ok(End::Done(Some(format!("Ela escreveu a história na conversa em vez de no arquivo. O app gravou para você em {path}."))));
                    }
                    let lie = |s: &str| {
                        (!acted && (hands || truth::did(s).is_some() || gate::claims_work(s) || gate::promises(s)))
                            || !seen.unverified(s).is_empty()
                            || (!front && gate::promises(s))
                            || (!broken.is_empty() && truth::delivers(s))
                    };
                    let facts = Facts {
                        request: &task.request,
                        reply: &said,
                        wrote_files: last_write.is_some(),
                        changed_anything: ok.iter().any(|a| tools::changes_something(&a.tool)),
                        acted,
                        read: seen.read(),
                        agreed,
                        memory_updated_after_write: mem_done || last_mem > last_write,
                        front,
                        loose: self.db.project(&task.project_id)?.kind == "chat",
                        work_started: started,
                        work_running: !self.db.open_works(&task.project_id)?.is_empty(),
                        past_writes,
                        unverified: &unverified,
                    };
                    // Avisada, ela pode dizer que não era o caso.
                    let no = text.trim().trim_end_matches(['.', '!']).eq_ignore_ascii_case("ok");
                    let verdict = match gate::check(&facts) {
                        Some(Rule::ProjectNotMade) if no && used_rules.contains_key(&Rule::ProjectNotMade) => None,
                        // Avisada, ela ficou muda: a promessa continua de pé.
                        None if promised && !facts.work_started && text.trim().is_empty() => Some(Rule::PromisedWithoutStarting),
                        v => v,
                    };
                    // História entregue com fala atrás de fala volta para ela desenvolver antes do aviso.
                    let rushes = if !front && facts.wrote_files && matches!(verdict, None | Some(Rule::MemoryBehind)) {
                        scene::pending(&root, &task.request, &msgs)
                    } else {
                        vec![]
                    };
                    let now = ok.iter().filter(|a| tools::is_write(&a.tool)).count();
                    // Sem gravação nova desde a última volta, ela decidiu deixar como está.
                    if !rushes.is_empty() && scenes < 3 && now > writes {
                        (scenes, writes) = (scenes + 1, now);
                        mem_done = facts.memory_updated_after_write;
                        if !text.is_empty() {
                            self.push(id, &mut msgs, Msg::Assistant { text: text.clone(), calls: vec![], raw: reply.raw })?;
                        }
                        self.push(id, &mut msgs, Msg::user(scene::nudge(&rushes)))?;
                        shown = before;
                        self.db.set_reply(id, &shown)?;
                        self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
                        self.activity(id, "Desenvolvendo as cenas de fala corrida");
                        continue;
                    }
                    if verdict.is_none() && shown.trim().is_empty() && !std::mem::replace(&mut blank, true) {
                        self.push(id, &mut msgs, Msg::user("[Conferência do app] Sua resposta chegou vazia para ele. Responda agora ao que ele disse, ou chame a ferramenta que o pedido precisa."))?;
                        continue;
                    }
                    // Depois destes avisos, um simples "ok" não entra na conversa.
                    if (used_rules.contains_key(&Rule::LongTextInChat) || used_rules.contains_key(&Rule::PromisedWithoutStarting) || used_rules.contains_key(&Rule::ProjectNotMade)) && no {
                        shown = before.clone();
                        self.db.set_reply(id, &shown)?;
                        self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
                    }
                    let raw_msg = Msg::Assistant { text: text.clone(), calls: vec![], raw: reply.raw };
                    let end = match verdict {
                        Some(rule) if again(&mut used_rules, rule) => {
                            promised |= matches!(rule, Rule::PromisedWithoutStarting | Rule::ProjectNotMade);
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            let nudge = if rule == Rule::UnverifiedClaim {
                                ledger::nudge(&unverified)
                            } else {
                                rule.nudge().to_string()
                            };
                            self.push(id, &mut msgs, Msg::user(nudge))?;
                            if matches!(rule, Rule::ClaimedWithoutDoing | Rule::UnverifiedClaim | Rule::NothingDone) {
                                self.show(id, &mut shown, before)?;
                            }
                            self.activity(id, "Conferindo se foi feito mesmo");
                            continue;
                        }
                        Some(rule @ (Rule::UnverifiedClaim | Rule::ClaimedWithoutDoing | Rule::NothingDone)) => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            // Ela insistiu: a frase falsa sai da tela, e quem conta o que houve é o app.
                            let whole = !acted && hands && !started;
                            let true_part = if whole { before.clone() } else { truth::without(&shown, lie) };
                            self.show(id, &mut shown, true_part)?;
                            let why = if unverified.is_empty() { "nada foi criado nem mudado".to_string() } else { unverified.join("; ") };
                            if !front {
                                End::Failed(if acted || !unverified.is_empty() {
                                    format!("O que ela contou não confere com o que o app viu: {why}. Toque em Continuar para ela fazer de verdade.")
                                } else {
                                    "Não foi feito: ela disse que terminou, mas nada foi criado nem mudado. Toque em Continuar para ela fazer de verdade.".into()
                                })
                            } else if whole && !facts.work_running && rule != Rule::NothingDone {
                                self.start_promised(&task, "")?;
                                End::Done(Some("Ela respondeu como se já tivesse feito, e nada tinha mudado. O app descartou a resposta e começou o trabalho de verdade.".into()))
                            } else {
                                End::Done(Some(format!("O app tirou da resposta o que não aconteceu: {why}.")))
                            }
                        }
                        Some(Rule::ProjectNotMade) => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            self.make_promised(&task)?;
                            if gate::plans_work(&task.request, &shown) && !facts.work_started && !facts.work_running {
                                self.start_promised(&task, &shown)?;
                            }
                            End::Done(None)
                        }
                        Some(Rule::PromisedWithoutStarting) => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            // Prometeu duas vezes e não começou: o app começa por ela. Com outro trabalho
                            // rodando, a promessa pode ser sobre ele, e começar de novo faria em dobro.
                            if facts.work_running {
                                End::Done(Some("Ela disse que ia fazer algo mais, mas só o trabalho que já estava rodando continua. Se era outra coisa, peça de novo.".into()))
                            } else {
                                // A mesma promessa duas vezes na tela não diz nada a mais.
                                if !text.is_empty() && before.ends_with(&text) {
                                    self.show(id, &mut shown, before)?;
                                }
                                self.start_promised(&task, &shown)?;
                                End::Done(None)
                            }
                        }
                        Some(Rule::StoppedAtPromise) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            let true_part = truth::without(&shown, lie);
                            self.show(id, &mut shown, true_part)?;
                            if facts.changed_anything {
                                End::Done(Some("Ela parou dizendo que ainda ia fazer mais. Confira se ficou completo.".into()))
                            } else {
                                End::Failed("Ela disse que ia fazer e parou sem gravar nada. Toque em Continuar para ela fazer de verdade.".into())
                            }
                        }
                        Some(Rule::MemoryBehind) => {
                            self.push(id, &mut msgs, raw_msg)?;
                            End::Done(Some("Os arquivos foram gravados, mas a memória do projeto não foi atualizada pelo modelo. O registro de tarefas guarda o que foi feito.".into()))
                        }
                        _ => {
                            if !text.is_empty() {
                                self.push(id, &mut msgs, raw_msg)?;
                            }
                            match self.finish(&shown)? {
                                End::Done(None) if !rushes.is_empty() => End::Done(Some(scene::note(&rushes))),
                                end => end,
                            }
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
            return Ok(End::Done(Some("O modelo respondeu vazio duas vezes seguidas. Mande de novo ou troque o modelo da especialidade.".into())));
        }
        Ok(End::Done(None))
    }

    fn push(&self, id: &str, msgs: &mut Vec<Msg>, m: Msg) -> Result<()> {
        self.db.add_step(id, &m)?;
        msgs.push(m);
        Ok(())
    }

    /// Troca o que está na tela.
    fn show(&self, id: &str, shown: &mut String, text: String) -> Result<()> {
        *shown = text;
        self.db.set_reply(id, shown)?;
        self.sink.emit(Event::Replace { task_id: id.into(), text: shown.clone() });
        Ok(())
    }

    /// "Pode", "bora": ele topou o que ela ofereceu, ou o que ele mesmo tinha pedido antes?
    fn agreed(&self, task: &Task) -> Result<bool> {
        if !truth::agrees(&task.request) {
            return Ok(false);
        }
        let old: Vec<_> = self.db.messages(&task.conversation_id)?.into_iter().filter(|m| m.task_id.as_deref() != Some(&task.id)).collect();
        let last = |role: &str| old.iter().rev().find(|m| m.role == role);
        Ok(last("assistant").is_some_and(|m| truth::offers(&m.text)) || last("user").is_some_and(|m| truth::needs_hands(&m.text)))
    }

    /// Como está o último trabalho desta conversa, quando não terminou bem.
    fn last_work(&self, task: &Task) -> Result<Option<&'static str>> {
        let works: Vec<_> = self.db.conversation_tasks(&task.conversation_id)?.into_iter().filter(|t| t.parent_id.is_some()).collect();
        let ever = works.iter().any(|t| t.status == "done");
        Ok(works.last().and_then(|t| match t.status.as_str() {
            "failed" => Some("falhou"),
            "stopped" => Some("foi parado por ele"),
            "interrupted" => Some("foi interrompido"),
            "paused_budget" => Some("está pausado no limite de gasto"),
            "running" | "queued" if !ever => Some("ainda não terminou"),
            _ => None,
        }))
    }

    /// Guarda no projeto a história que ela escreveu na conversa em vez de no arquivo.
    async fn save_pasted(&self, task: &Task, root: &Path, text: &str) -> Result<String> {
        let lock = self.lock_for(&task.project_id);
        let _one = lock.lock().await;
        let title = text.lines().find_map(|l| l.trim().strip_prefix('#').map(|t| t.trim_start_matches('#').trim())).filter(|t| !t.is_empty());
        let name: String = title.unwrap_or(task.request.lines().next().unwrap_or("texto")).chars().take(50).map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect();
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let path = (1..).map(|n| if n == 1 { format!("Textos/{name}.md") } else { format!("Textos/{name} {n}.md") }).find(|p| !root.join(p).exists()).unwrap_or_default();
        files::write_bytes(root, &path, text.as_bytes())?;
        let action = self.db.add_action(&task.id, "write_file", &path, true, &format!("Ela mandou na conversa e o app gravou: {} palavras", text.split_whitespace().count()))?;
        self.sink.emit(Event::Action { action });
        Ok(path)
    }

    /// Abre de verdade o app que ela acabou de fazer e anota o que aconteceu. Só de novo se algo mudou.
    async fn try_app(&self, id: &str, root: &Path, before: &ledger::Snapshot, resumed: bool, tried: &mut u64) -> Result<()> {
        let acts = self.db.actions(id)?;
        let seen = ledger::Seen {
            root, plugins: &self.plugins_dir, request: "", actions: &acts, before, after: ledger::snapshot(root),
            front: false, past_writes: false, resumed, last_work: None,
        };
        let (pages, now) = (seen.pages(), seen.screens());
        if pages.is_empty() || *tried == now {
            return Ok(());
        }
        *tried = now;
        let _one = self.trying.lock().await;
        for page in pages {
            self.activity(id, "Abrindo o app para testar");
            let (site, name) = crate::preview::open(root, &page)?;
            *self.trial.lock().unwrap() = Some(site);
            let token = new_id();
            let Some(c) = self.ask_screen(&token, Event::AppCheck { token: token.clone(), name, path: page.clone() }).await else { return Ok(()) };
            let detail = if c.problems.is_empty() { format!("O app abriu e tocou nos botões ({}), sem erro", c.buttons) } else { format!("deu erro quando o app abriu: {}", c.problems.join("; ")) };
            let action = self.db.add_action(id, "app_check", &page, c.problems.is_empty(), &detail)?;
            self.sink.emit(Event::Action { action });
        }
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

/// Conta mais uma devolução e diz se ela ainda cabe.
fn again(used: &mut HashMap<Rule, u8>, rule: Rule) -> bool {
    let n = used.entry(rule).or_default();
    *n += 1;
    *n <= rule.chances()
}

/// A área é onde o projeto mora: cada um é de Projetos ou do Code.
fn area_of(p: &Project) -> &'static str {
    match p.kind.as_str() {
        "chat" => "chat",
        "code" => "code",
        _ => "projetos",
    }
}

fn media_of(m: &Msg) -> Vec<&String> {
    match m {
        Msg::User { media, .. } => media.iter().collect(),
        Msg::Results { results } => results.iter().flat_map(|r| &r.media).collect(),
        Msg::Assistant { .. } => vec![],
    }
}

fn note_msg(note: &str) -> Msg {
    Msg::User { blocks: vec![format!("[Recado dele, durante o trabalho] {note}")], cache: false, media: media::paths(note) }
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
        "copy_file" => "Copiando arquivo",
        "read_file" => "Lendo arquivo",
        "list_files" => "Olhando a pasta",
        "update_memory" => "Atualizando a memória",
        "save_records" => "Atualizando as fichas",
        "start_work" | "adjust_work" | "pause_work" | "resume_work" => "Combinando o trabalho",
        "read_records" => "Consultando as fichas",
        "plugin_create" => "Criando o plug-in",
        "plugin_update" => "Ajustando o plug-in",
        t if t.starts_with("plugin_") => "Mexendo nos plug-ins",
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
