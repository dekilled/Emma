//! SQLite local, já no formato que a sincronização futura precisa: identificador único por
//! registro, aparelho de origem, exclusão marcada (nunca apagada) e diário de mudanças
//! alimentado por gatilhos, que nenhuma escrita consegue esquecer.

use crate::model::*;
use crate::{err, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

const TABLES: &[&str] = &[
    "providers", "models", "profiles", "projects", "conversations", "messages", "tasks",
    "steps", "actions", "usage", "memory", "memory_items", "records", "base_files",
];

const SCHEMA_V1: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE changes(
  seq INTEGER PRIMARY KEY AUTOINCREMENT, tbl TEXT NOT NULL, row_id TEXT NOT NULL,
  op TEXT NOT NULL, device_id TEXT NOT NULL, at TEXT NOT NULL);
CREATE TABLE providers(id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, base_url TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE models(id TEXT PRIMARY KEY, provider_id TEXT NOT NULL, name TEXT NOT NULL,
  price_in REAL NOT NULL, price_out REAL NOT NULL, price_cache_read REAL NOT NULL, price_cache_write REAL NOT NULL,
  max_output INTEGER NOT NULL, reasoning INTEGER NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE profiles(id TEXT PRIMARY KEY, key TEXT NOT NULL, name TEXT NOT NULL, persona TEXT NOT NULL,
  model_id TEXT, effort TEXT NOT NULL, device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, instructions TEXT NOT NULL, folder TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE conversations(id TEXT PRIMARY KEY, project_id TEXT NOT NULL, title TEXT NOT NULL, profile_id TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE messages(id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, task_id TEXT, role TEXT NOT NULL,
  text TEXT NOT NULL, created_at TEXT NOT NULL, device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE INDEX messages_conv ON messages(conversation_id, id);
CREATE TABLE tasks(id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, project_id TEXT NOT NULL, parent_id TEXT,
  profile_id TEXT NOT NULL, model_id TEXT NOT NULL, request TEXT NOT NULL, system TEXT NOT NULL,
  status TEXT NOT NULL, error TEXT, warning TEXT, limit_usd REAL NOT NULL, created_at TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE INDEX tasks_project ON tasks(project_id, id);
CREATE TABLE steps(id TEXT PRIMARY KEY, task_id TEXT NOT NULL, idx INTEGER NOT NULL, msg TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE UNIQUE INDEX steps_task ON steps(task_id, idx);
CREATE TABLE actions(id TEXT PRIMARY KEY, task_id TEXT NOT NULL, tool TEXT NOT NULL, target TEXT NOT NULL,
  ok INTEGER NOT NULL, detail TEXT NOT NULL, created_at TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE INDEX actions_task ON actions(task_id, id);
CREATE TABLE usage(id TEXT PRIMARY KEY, task_id TEXT NOT NULL, model TEXT NOT NULL,
  input INTEGER NOT NULL, output INTEGER NOT NULL, cache_read INTEGER NOT NULL, cache_write INTEGER NOT NULL,
  estimated INTEGER NOT NULL, cost_usd REAL NOT NULL, created_at TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE INDEX usage_task ON usage(task_id);
CREATE TABLE memory(id TEXT PRIMARY KEY, work_instructions TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT '',
  where_stopped TEXT NOT NULL DEFAULT '', device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE memory_items(id TEXT PRIMARY KEY, project_id TEXT NOT NULL, text TEXT NOT NULL, done INTEGER NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE records(id TEXT PRIMARY KEY, project_id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL,
  content TEXT NOT NULL, device_id TEXT, updated_at TEXT, deleted_at TEXT);
CREATE TABLE base_files(id TEXT PRIMARY KEY, project_id TEXT NOT NULL, path TEXT NOT NULL,
  device_id TEXT, updated_at TEXT, deleted_at TEXT);
";

/// Fichas separadas por história dentro do projeto.
const SCHEMA_V2: &str = "ALTER TABLE records ADD COLUMN story TEXT NOT NULL DEFAULT '';";

/// Conversas soltas da área Chat e a área de onde cada tarefa saiu.
const SCHEMA_V4: &str = "ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'projeto';
ALTER TABLE projects ADD COLUMN closed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN area TEXT NOT NULL DEFAULT 'projetos';";

/// As ferramentas oferecidas no começo da tarefa. Retomar com outra lista faria a Anthropic recusar o pedido.
const SCHEMA_V6: &str = "ALTER TABLE tasks ADD COLUMN tools TEXT;";

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub struct Db {
    conn: Mutex<Connection>,
    device: String,
}

const PERSONALITY: &str = "Você é a Emma, parceira do dono deste app. Fale em português do Brasil, com carinho, bom humor e naturalidade, como uma amiga próxima. Seja direta.";

fn skill(kind: &str) -> &'static str {
    match kind {
        "code" => "Aqui você é a programadora da dupla: prática, cuidadosa e honesta sobre o que não foi testado.",
        "story" => "Aqui você é a escritora da dupla: escreve com profundidade, voz própria e respeito absoluto ao que já foi estabelecido.",
        _ => "Aqui você é a companhia do dia a dia: conversa, planeja junto e põe a mão na massa quando ele pede.",
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        Self::init(Connection::open(path)?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 6 {
            return err("Este banco foi criado por uma versão mais nova do Lumna. Atualize o app.");
        }
        if version == 0 {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA_V1)?;
            tx.execute("INSERT INTO meta VALUES('device_id',?1)", [new_id()])?;
            for t in TABLES {
                for (op, ev) in [("insert", "INSERT"), ("update", "UPDATE")] {
                    tx.execute_batch(&format!(
                        "CREATE TRIGGER {t}_{op} AFTER {ev} ON {t} BEGIN
                         INSERT INTO changes(tbl,row_id,op,device_id,at) VALUES('{t}',NEW.id,
                           CASE WHEN NEW.deleted_at IS NOT NULL THEN 'delete' ELSE '{op}' END,
                           (SELECT value FROM meta WHERE key='device_id'),
                           strftime('%Y-%m-%dT%H:%M:%fZ','now')); END;"
                    ))?;
                }
            }
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }
        if version < 2 {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA_V2)?;
            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
        }
        if version < 3 {
            // O limite de fábrica era 0,50 e passou a 2. Sai só o valor antigo: outro valor foi escolha da pessoa.
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM meta WHERE key='task_limit_usd' AND value='0.5'", [])?;
            tx.pragma_update(None, "user_version", 3)?;
            tx.commit()?;
        }
        if version < 4 {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA_V4)?;
            tx.pragma_update(None, "user_version", 4)?;
            tx.commit()?;
        }
        let device = conn.query_row("SELECT value FROM meta WHERE key='device_id'", [], |r| r.get(0))?;
        let db = Db { conn: Mutex::new(conn), device };
        if version < 5 {
            db.c().execute_batch("BEGIN IMMEDIATE")?;
            let moved = if db.profiles()?.is_empty() { db.seed() } else { crate::emma::split(&db) };
            if moved.is_err() {
                db.c().execute_batch("ROLLBACK")?;
            }
            moved?;
            db.c().execute_batch("PRAGMA user_version=5; COMMIT")?;
        }
        if version < 6 {
            db.c().execute_batch(&format!("BEGIN IMMEDIATE; {SCHEMA_V6} PRAGMA user_version=6; COMMIT"))?;
        }
        Ok(db)
    }

    fn seed(&self) -> Result<()> {
        let p = Provider {
            id: new_id(),
            name: "Anthropic".into(),
            kind: "anthropic".into(),
            base_url: "https://api.anthropic.com".into(),
        };
        self.save_provider(&p)?;
        let mut first = None;
        // Preços oficiais da Anthropic em dezembro de 2026. São editáveis na tela.
        for (name, i, o, r) in [
            ("claude-opus-5-6", 4.0, 20.0, 0.2),
            ("claude-sonnet-5-6", 2.0, 10.0, 0.1),
            ("claude-haiku-5-5", 0.1, 0.5, 0.01),
        ] {
            let m = Model {
                id: new_id(),
                provider_id: p.id.clone(),
                name: name.into(),
                price_in: i,
                price_out: o,
                price_cache_read: r,
                price_cache_write: i * 1.25,
                max_output: 32000,
                reasoning: true,
            };
            self.save_model(&m)?;
            first.get_or_insert(m.id);
        }
        for (key, name, effort) in [("chat", "Conversa", "low"), ("story", "História", ""), ("code", "Código", "")] {
            self.save_profile(&Profile {
                id: new_id(),
                key: key.into(),
                name: name.into(),
                persona: skill(key).into(),
                model_id: None,
                effort: effort.into(),
            })?;
        }
        crate::emma::save(self, PERSONALITY, &first.unwrap_or_default(), "high")
    }

    fn c(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn many<T>(&self, sql: &str, p: impl rusqlite::Params, f: impl FnMut(&Row) -> rusqlite::Result<T>) -> Result<Vec<T>> {
        let c = self.c();
        let mut st = c.prepare(sql)?;
        let v = st.query_map(p, f)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    fn one<T>(&self, what: &str, sql: &str, id: &str, f: impl FnOnce(&Row) -> rusqlite::Result<T>) -> Result<T> {
        match self.c().query_row(sql, [id], f).optional()? {
            Some(v) => Ok(v),
            None => err(format!("{what} não encontrado.")),
        }
    }

    pub fn soft_delete(&self, table: &str, id: &str) -> Result<()> {
        if !TABLES.contains(&table) {
            return err("Tabela desconhecida.");
        }
        self.c().execute(
            &format!("UPDATE {table} SET deleted_at=?2, updated_at=?2, device_id=?3 WHERE id=?1 AND deleted_at IS NULL"),
            params![id, now(), self.device],
        )?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.c().query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0)).optional()?)
    }
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.c().execute(
            "INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [key, value],
        )?;
        Ok(())
    }
    pub fn task_limit(&self) -> f64 {
        self.setting("task_limit_usd").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(2.0)
    }
    pub fn idle_secs(&self) -> u64 {
        self.setting("idle_secs").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(90)
    }

    // Provedores, modelos e perfis

    pub fn providers(&self) -> Result<Vec<Provider>> {
        self.many("SELECT * FROM providers WHERE deleted_at IS NULL ORDER BY id", [], provider)
    }
    pub fn provider(&self, id: &str) -> Result<Provider> {
        self.one("Provedor", "SELECT * FROM providers WHERE id=?1 AND deleted_at IS NULL", id, provider)
    }
    pub fn save_provider(&self, p: &Provider) -> Result<()> {
        self.c().execute(
            "INSERT INTO providers(id,name,kind,base_url,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET name=?2,kind=?3,base_url=?4,device_id=?5,updated_at=?6",
            params![p.id, p.name, p.kind, p.base_url, self.device, now()],
        )?;
        Ok(())
    }
    pub fn models(&self) -> Result<Vec<Model>> {
        self.many(
            "SELECT m.* FROM models m JOIN providers p ON p.id=m.provider_id AND p.deleted_at IS NULL
             WHERE m.deleted_at IS NULL ORDER BY m.id",
            [],
            model,
        )
    }
    pub fn model(&self, id: &str) -> Result<Model> {
        self.one("Modelo", "SELECT * FROM models WHERE id=?1 AND deleted_at IS NULL", id, model)
    }
    pub fn save_model(&self, m: &Model) -> Result<()> {
        self.c().execute(
            "INSERT INTO models(id,provider_id,name,price_in,price_out,price_cache_read,price_cache_write,max_output,reasoning,device_id,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(id) DO UPDATE SET provider_id=?2,name=?3,price_in=?4,price_out=?5,price_cache_read=?6,
               price_cache_write=?7,max_output=?8,reasoning=?9,device_id=?10,updated_at=?11",
            params![m.id, m.provider_id, m.name, m.price_in, m.price_out, m.price_cache_read, m.price_cache_write,
                m.max_output, m.reasoning, self.device, now()],
        )?;
        Ok(())
    }
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        self.many("SELECT * FROM profiles WHERE deleted_at IS NULL ORDER BY id", [], profile)
    }
    pub fn profile(&self, id: &str) -> Result<Profile> {
        // A especialidade pode ter sido removida com conversas ainda nela: elas seguem com a primeira.
        let all = self.profiles()?;
        all.iter().find(|p| p.id == id).or(all.first()).cloned().ok_or(crate::Error("Nenhuma especialidade cadastrada.".into()))
    }
    pub fn save_profile(&self, p: &Profile) -> Result<()> {
        self.c().execute(
            "INSERT INTO profiles(id,key,name,persona,model_id,effort,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET key=?2,name=?3,persona=?4,model_id=?5,effort=?6,device_id=?7,updated_at=?8",
            params![p.id, p.key, p.name, p.persona, p.model_id, p.effort, self.device, now()],
        )?;
        Ok(())
    }

    // Projetos e conversas

    pub fn projects(&self) -> Result<Vec<Project>> {
        self.many("SELECT * FROM projects WHERE deleted_at IS NULL ORDER BY updated_at DESC", [], project)
    }
    pub fn project(&self, id: &str) -> Result<Project> {
        self.one("Projeto", "SELECT * FROM projects WHERE id=?1 AND deleted_at IS NULL", id, project)
    }
    pub fn revive_project(&self, id: &str) -> Result<()> {
        self.c().execute("UPDATE projects SET deleted_at=NULL,updated_at=?2 WHERE id=?1", params![id, now()])?;
        Ok(())
    }
    /// Inclui os projetos tirados da lista, para não trazê-los de volta sem pedido.
    pub fn project_known(&self, id: &str) -> Result<bool> {
        Ok(self.c().query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get(0))?)
    }
    pub fn save_project(&self, id: &str, name: &str, instructions: &str, folder: &str) -> Result<Project> {
        self.c().execute(
            "INSERT INTO projects(id,name,instructions,folder,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET name=?2,instructions=?3,folder=?4,device_id=?5,updated_at=?6",
            params![id, name, instructions, folder, self.device, now()],
        )?;
        self.project(id)
    }
    pub fn set_project_kind(&self, id: &str, kind: &str) -> Result<Project> {
        self.c().execute("UPDATE projects SET kind=?2,updated_at=?3 WHERE id=?1", params![id, kind, now()])?;
        self.project(id)
    }
    pub fn set_closed(&self, id: &str, closed: bool) -> Result<Project> {
        self.c().execute("UPDATE projects SET closed=?2,updated_at=?3 WHERE id=?1", params![id, closed, now()])?;
        self.project(id)
    }
    /// Falas de todas as conversas que têm alguma das palavras, as mais novas primeiro. Workspace
    /// fechado e o que foi falado no Code ficam de fora. Devolve (projeto, data, autor, texto).
    pub fn search_messages(&self, words: &[String], skip_conversation: &str) -> Result<Vec<(String, String, String, String)>> {
        let mut all = self.many(
            "SELECT p.name,m.created_at,m.role,m.text FROM messages m
             JOIN conversations c ON c.id=m.conversation_id AND c.deleted_at IS NULL
             JOIN projects p ON p.id=c.project_id AND p.deleted_at IS NULL AND p.closed=0
             LEFT JOIN tasks t ON t.id=m.task_id
             WHERE m.deleted_at IS NULL AND m.role<>'work' AND c.id<>?1 AND COALESCE(t.area,'')<>'code' ORDER BY m.id DESC LIMIT 20000",
            [skip_conversation],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let hits = |t: &str| { let t = t.to_lowercase(); words.iter().filter(|w| t.contains(w.as_str())).count() };
        all.retain(|m: &(String, String, String, String)| hits(&m.3) > 0);
        all.sort_by_key(|m| std::cmp::Reverse(hits(&m.3)));
        all.truncate(12);
        Ok(all)
    }
    /// Último pedido de cada projeto, para as listas mostrarem o mais recente primeiro.
    pub fn activity(&self) -> Result<Vec<(String, String)>> {
        self.many("SELECT project_id,MAX(created_at) FROM tasks WHERE deleted_at IS NULL GROUP BY project_id", [], |r| Ok((r.get(0)?, r.get(1)?)))
    }
    /// Contagens reais por projeto para os filtros do Retomar: mensagens e anexos citados nelas.
    pub fn project_stats(&self) -> Result<Vec<(String, i64, i64)>> {
        self.many(
            "SELECT c.project_id,COUNT(m.id),COALESCE(SUM((LENGTH(m.text)-LENGTH(REPLACE(m.text,'[Anexo: ','')))/8),0)
             FROM conversations c LEFT JOIN messages m ON m.conversation_id=c.id AND m.deleted_at IS NULL
             WHERE c.deleted_at IS NULL GROUP BY c.project_id",
            [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }
    pub fn conversations(&self, project_id: &str) -> Result<Vec<Conversation>> {
        self.many(
            "SELECT * FROM conversations WHERE project_id=?1 AND deleted_at IS NULL ORDER BY updated_at DESC",
            [project_id],
            conversation,
        )
    }
    pub fn conversation(&self, id: &str) -> Result<Conversation> {
        self.one("Conversa", "SELECT * FROM conversations WHERE id=?1 AND deleted_at IS NULL", id, conversation)
    }
    pub fn save_conversation(&self, id: &str, project_id: &str, title: &str, profile_id: &str) -> Result<Conversation> {
        self.c().execute(
            "INSERT INTO conversations(id,project_id,title,profile_id,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET title=?3,profile_id=?4,device_id=?5,updated_at=?6",
            params![id, project_id, title, profile_id, self.device, now()],
        )?;
        self.conversation(id)
    }

    pub fn messages(&self, conversation_id: &str) -> Result<Vec<Message>> {
        self.many(
            "SELECT * FROM messages WHERE conversation_id=?1 AND deleted_at IS NULL ORDER BY id",
            [conversation_id],
            message,
        )
    }
    pub fn add_message(&self, conversation_id: &str, task_id: &str, role: &str, text: &str) -> Result<Message> {
        let m = Message {
            id: new_id(),
            conversation_id: conversation_id.into(),
            task_id: Some(task_id.into()),
            role: role.into(),
            text: text.into(),
            created_at: now(),
        };
        self.c().execute(
            "INSERT INTO messages(id,conversation_id,task_id,role,text,created_at,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?6)",
            params![m.id, m.conversation_id, m.task_id, m.role, m.text, m.created_at, self.device],
        )?;
        Ok(m)
    }
    pub fn restore_message(&self, m: &Message) -> Result<()> {
        self.c().execute(
            "INSERT OR IGNORE INTO messages(id,conversation_id,task_id,role,text,created_at,device_id,updated_at) VALUES(?1,?2,NULL,?3,?4,?5,?6,?5)",
            params![m.id, m.conversation_id, m.role, m.text, m.created_at, self.device],
        )?;
        Ok(())
    }
    pub fn set_reply(&self, task_id: &str, text: &str) -> Result<()> {
        self.c().execute(
            "UPDATE messages SET text=?2,updated_at=?3 WHERE task_id=?1 AND role<>'user'",
            params![task_id, text, now()],
        )?;
        Ok(())
    }
    pub fn reply(&self, task_id: &str) -> Result<Message> {
        self.one("Mensagem", "SELECT * FROM messages WHERE task_id=?1 AND role<>'user' ORDER BY id DESC LIMIT 1", task_id, message)
    }

    // Tarefas

    pub fn add_task(&self, t: &Task, system: &str) -> Result<()> {
        self.c().execute(
            "INSERT INTO tasks(id,conversation_id,project_id,parent_id,profile_id,model_id,request,system,status,limit_usd,created_at,device_id,updated_at,area)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?11,?13)",
            params![t.id, t.conversation_id, t.project_id, t.parent_id, t.profile_id, t.model_id, t.request, system,
                t.status, t.limit_usd, t.created_at, self.device, t.area],
        )?;
        Ok(())
    }
    pub fn task(&self, id: &str) -> Result<Task> {
        self.one("Tarefa", &format!("{TASK_SQL} WHERE t.id=?1"), id, task)
    }
    pub fn task_system(&self, id: &str) -> Result<String> {
        self.one("Tarefa", "SELECT system FROM tasks WHERE id=?1", id, |r| r.get(0))
    }
    pub fn task_tools(&self, id: &str) -> Result<Option<String>> {
        self.one("Tarefa", "SELECT tools FROM tasks WHERE id=?1", id, |r| r.get(0))
    }
    /// Nulo quando a tarefa acaba: daí em diante a lista não serve para mais nada.
    pub fn set_task_tools(&self, id: &str, tools: Option<&str>) -> Result<()> {
        self.c().execute("UPDATE tasks SET tools=?2 WHERE id=?1", params![id, tools])?;
        Ok(())
    }
    pub fn tasks(&self, project_id: &str, limit: i64) -> Result<Vec<Task>> {
        self.many(
            &format!("{TASK_SQL} WHERE t.project_id=?1 AND t.deleted_at IS NULL ORDER BY t.id DESC LIMIT ?2"),
            params![project_id, limit],
            task,
        )
    }
    pub fn conversation_tasks(&self, conversation_id: &str) -> Result<Vec<Task>> {
        self.many(
            &format!("{TASK_SQL} WHERE t.conversation_id=?1 AND t.deleted_at IS NULL ORDER BY t.id"),
            [conversation_id],
            task,
        )
    }
    pub fn set_task(&self, id: &str, status: &str, error: Option<&str>, warning: Option<&str>) -> Result<Task> {
        self.c().execute(
            "UPDATE tasks SET status=?2,error=?3,warning=?4,updated_at=?5,device_id=?6 WHERE id=?1",
            params![id, status, error, warning, now(), self.device],
        )?;
        self.task(id)
    }
    /// Trabalhos rodando ou na fila, na ordem em que foram pedidos.
    pub fn open_works(&self, project_id: &str) -> Result<Vec<Task>> {
        self.many(
            &format!("{TASK_SQL} WHERE t.project_id=?1 AND t.parent_id IS NOT NULL AND t.status IN ('running','queued') ORDER BY t.id"),
            [project_id],
            task,
        )
    }
    pub fn set_request(&self, id: &str, request: &str) -> Result<()> {
        self.c().execute("UPDATE tasks SET request=?2,updated_at=?3 WHERE id=?1", params![id, request, now()])?;
        Ok(())
    }
    /// Algum arquivo já foi gravado de verdade neste projeto.
    pub fn has_writes(&self, project_id: &str) -> Result<bool> {
        Ok(self.c().query_row(
            "SELECT EXISTS(SELECT 1 FROM actions a JOIN tasks t ON t.id=a.task_id
             WHERE t.project_id=?1 AND a.ok=1 AND a.tool IN ('write_file','edit_file'))",
            [project_id],
            |r| r.get(0),
        )?)
    }
    pub fn raise_limit(&self, id: &str, extra: f64) -> Result<()> {
        self.c().execute(
            "UPDATE tasks SET limit_usd=limit_usd+?2,updated_at=?3 WHERE id=?1",
            params![id, extra, now()],
        )?;
        Ok(())
    }
    /// Ao abrir o app: o que estava rodando quando ele fechou vira "interrompida".
    pub fn mark_interrupted(&self) -> Result<usize> {
        Ok(self.c().execute(
            "UPDATE tasks SET status='interrupted',error='O app foi fechado durante a tarefa. Dá para continuar de onde parou.',updated_at=?1 WHERE status IN ('running','queued') AND device_id=?2",
            params![now(), self.device],
        )?)
    }

    pub fn steps(&self, task_id: &str) -> Result<Vec<Msg>> {
        let raw: Vec<String> =
            self.many("SELECT msg FROM steps WHERE task_id=?1 ORDER BY idx", [task_id], |r| r.get(0))?;
        raw.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
    }
    pub fn add_step(&self, task_id: &str, msg: &Msg) -> Result<()> {
        self.c().execute(
            "INSERT INTO steps(id,task_id,idx,msg,device_id,updated_at)
             VALUES(?1,?2,(SELECT COALESCE(MAX(idx),-1)+1 FROM steps WHERE task_id=?2),?3,?4,?5)",
            params![new_id(), task_id, serde_json::to_string(msg)?, self.device, now()],
        )?;
        Ok(())
    }

    pub fn add_action(&self, task_id: &str, tool: &str, target: &str, ok: bool, detail: &str) -> Result<Action> {
        let a = Action {
            id: new_id(),
            task_id: task_id.into(),
            tool: tool.into(),
            target: target.into(),
            ok,
            detail: detail.into(),
            created_at: now(),
        };
        self.c().execute(
            "INSERT INTO actions(id,task_id,tool,target,ok,detail,created_at,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?7)",
            params![a.id, a.task_id, a.tool, a.target, a.ok, a.detail, a.created_at, self.device],
        )?;
        Ok(a)
    }
    pub fn actions(&self, task_id: &str) -> Result<Vec<Action>> {
        self.many("SELECT * FROM actions WHERE task_id=?1 ORDER BY id", [task_id], action)
    }

    pub fn add_usage(&self, task_id: &str, model: &Model, u: &Usage) -> Result<f64> {
        let cost = model.cost(u);
        self.c().execute(
            "INSERT INTO usage(id,task_id,model,input,output,cache_read,cache_write,estimated,cost_usd,created_at,device_id,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?10)",
            params![new_id(), task_id, model.name, u.input, u.output, u.cache_read, u.cache_write, u.estimated, cost, now(), self.device],
        )?;
        Ok(cost)
    }
    /// (total do projeto, total geral, total do mês)
    pub fn spending(&self, project_id: &str) -> Result<(f64, f64, f64)> {
        let c = self.c();
        let p = c.query_row(
            "SELECT COALESCE(SUM(u.cost_usd),0) FROM usage u JOIN tasks t ON t.id=u.task_id WHERE t.project_id=?1",
            [project_id],
            |r| r.get(0),
        )?;
        let all = c.query_row("SELECT COALESCE(SUM(cost_usd),0) FROM usage", [], |r| r.get(0))?;
        let month = chrono::Local::now().format("%Y-%m").to_string();
        let m = c.query_row(
            "SELECT COALESCE(SUM(cost_usd),0) FROM usage WHERE strftime('%Y-%m',created_at,'localtime')=?1",
            [month],
            |r| r.get(0),
        )?;
        Ok((p, all, m))
    }

    // Memória do projeto

    pub fn memory(&self, project_id: &str) -> Result<Memory> {
        Ok(self
            .c()
            .query_row(
                "SELECT work_instructions,status,where_stopped FROM memory WHERE id=?1",
                [project_id],
                |r| Ok(Memory { work_instructions: r.get(0)?, status: r.get(1)?, where_stopped: r.get(2)? }),
            )
            .optional()?
            .unwrap_or_default())
    }
    pub fn save_memory(&self, project_id: &str, m: &Memory) -> Result<()> {
        self.c().execute(
            "INSERT INTO memory(id,work_instructions,status,where_stopped,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET work_instructions=?2,status=?3,where_stopped=?4,device_id=?5,updated_at=?6",
            params![project_id, m.work_instructions, m.status, m.where_stopped, self.device, now()],
        )?;
        Ok(())
    }
    pub fn memory_items(&self, project_id: &str) -> Result<Vec<MemoryItem>> {
        self.many(
            "SELECT * FROM memory_items WHERE project_id=?1 AND deleted_at IS NULL ORDER BY updated_at",
            [project_id],
            |r| Ok(MemoryItem { id: r.get("id")?, project_id: r.get("project_id")?, text: r.get("text")?, done: r.get("done")? }),
        )
    }
    pub fn save_memory_item(&self, i: &MemoryItem) -> Result<()> {
        self.c().execute(
            "INSERT INTO memory_items(id,project_id,text,done,device_id,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET text=?3,done=?4,device_id=?5,updated_at=?6",
            params![i.id, i.project_id, i.text, i.done, self.device, now()],
        )?;
        Ok(())
    }
    pub fn records(&self, project_id: &str) -> Result<Vec<Record>> {
        self.many(
            "SELECT * FROM records WHERE project_id=?1 AND deleted_at IS NULL ORDER BY story,kind,name",
            [project_id],
            |r| {
                Ok(Record {
                    id: r.get("id")?,
                    project_id: r.get("project_id")?,
                    story: r.get("story")?,
                    kind: r.get("kind")?,
                    name: r.get("name")?,
                    content: r.get("content")?,
                })
            },
        )
    }
    pub fn save_record(&self, r: &Record) -> Result<()> {
        self.c().execute(
            "INSERT INTO records(id,project_id,kind,name,content,device_id,updated_at,story) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET kind=?3,name=?4,content=?5,device_id=?6,updated_at=?7,story=?8",
            params![r.id, r.project_id, r.kind, r.name, r.content, self.device, now(), r.story.trim()],
        )?;
        Ok(())
    }
    pub fn base_files(&self, project_id: &str) -> Result<Vec<String>> {
        self.many(
            "SELECT path FROM base_files WHERE project_id=?1 AND deleted_at IS NULL ORDER BY path",
            [project_id],
            |r| r.get(0),
        )
    }
    pub fn set_base_file(&self, project_id: &str, path: &str, on: bool) -> Result<()> {
        let id = format!("{project_id}:{path}");
        self.c().execute(
            "INSERT INTO base_files(id,project_id,path,device_id,updated_at,deleted_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET device_id=?4,updated_at=?5,deleted_at=?6",
            params![id, project_id, path, self.device, now(), if on { None } else { Some(now()) }],
        )?;
        Ok(())
    }

    pub fn change_count(&self) -> Result<i64> {
        Ok(self.c().query_row("SELECT COUNT(*) FROM changes", [], |r| r.get(0))?)
    }
}

const TASK_SQL: &str = "SELECT t.*, (SELECT COALESCE(SUM(cost_usd),0) FROM usage u WHERE u.task_id=t.id) AS cost_usd FROM tasks t";

fn provider(r: &Row) -> rusqlite::Result<Provider> {
    Ok(Provider { id: r.get("id")?, name: r.get("name")?, kind: r.get("kind")?, base_url: r.get("base_url")? })
}
fn model(r: &Row) -> rusqlite::Result<Model> {
    Ok(Model {
        id: r.get("id")?,
        provider_id: r.get("provider_id")?,
        name: r.get("name")?,
        price_in: r.get("price_in")?,
        price_out: r.get("price_out")?,
        price_cache_read: r.get("price_cache_read")?,
        price_cache_write: r.get("price_cache_write")?,
        max_output: r.get("max_output")?,
        reasoning: r.get("reasoning")?,
    })
}
fn profile(r: &Row) -> rusqlite::Result<Profile> {
    Ok(Profile {
        id: r.get("id")?,
        key: r.get("key")?,
        name: r.get("name")?,
        persona: r.get("persona")?,
        model_id: r.get("model_id")?,
        effort: r.get("effort")?,
    })
}
fn project(r: &Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get("id")?,
        name: r.get("name")?,
        instructions: r.get("instructions")?,
        folder: r.get("folder")?,
        kind: r.get("kind")?,
        closed: r.get("closed")?,
        updated_at: r.get("updated_at")?,
    })
}
fn conversation(r: &Row) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: r.get("id")?,
        project_id: r.get("project_id")?,
        title: r.get("title")?,
        profile_id: r.get("profile_id")?,
        updated_at: r.get("updated_at")?,
    })
}
fn message(r: &Row) -> rusqlite::Result<Message> {
    Ok(Message {
        id: r.get("id")?,
        conversation_id: r.get("conversation_id")?,
        task_id: r.get("task_id")?,
        role: r.get("role")?,
        text: r.get("text")?,
        created_at: r.get("created_at")?,
    })
}
fn action(r: &Row) -> rusqlite::Result<Action> {
    Ok(Action {
        id: r.get("id")?,
        task_id: r.get("task_id")?,
        tool: r.get("tool")?,
        target: r.get("target")?,
        ok: r.get("ok")?,
        detail: r.get("detail")?,
        created_at: r.get("created_at")?,
    })
}
fn task(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get("id")?,
        conversation_id: r.get("conversation_id")?,
        project_id: r.get("project_id")?,
        parent_id: r.get("parent_id")?,
        profile_id: r.get("profile_id")?,
        model_id: r.get("model_id")?,
        request: r.get("request")?,
        area: r.get("area")?,
        status: r.get("status")?,
        error: r.get("error")?,
        warning: r.get("warning")?,
        limit_usd: r.get("limit_usd")?,
        cost_usd: r.get("cost_usd")?,
        created_at: r.get("created_at")?,
    })
}
