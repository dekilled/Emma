//! Testes de ponta a ponta do núcleo, com um provedor simulado falando o protocolo real por HTTP.

use lumna_core::{api::dispatch, Engine, Event, EventSink, MemorySecrets};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Bodies = Arc<Mutex<Vec<Value>>>;

enum R {
    Sse(Vec<Value>),
    Status(u16, Value),
    /// Manda o começo e fica em silêncio.
    Hang(Vec<Value>),
    /// Manda o começo e derruba a conexão.
    Drop(Vec<Value>),
}

async fn server(script: impl Fn(usize, &Value) -> R + Send + Sync + 'static) -> (String, Bodies) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let bodies: Bodies = Default::default();
    let (b, script) = (bodies.clone(), Arc::new(script));
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (b, script) = (b.clone(), script.clone());
            tokio::spawn(async move {
                let mut buf = vec![];
                let mut tmp = [0u8; 65536];
                let body: Value = loop {
                    let n = s.read(&mut tmp).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                    let len: usize = head.split("content-length: ").nth(1).unwrap().lines().next().unwrap().trim().parse().unwrap();
                    if buf.len() >= h + 4 + len {
                        break serde_json::from_slice(&buf[h + 4..h + 4 + len]).unwrap();
                    }
                };
                let n = {
                    let mut b = b.lock().unwrap();
                    b.push(body.clone());
                    b.len() - 1
                };
                let sse = |evs: &[Value]| -> String {
                    evs.iter()
                        .map(|e| match e.get("type") {
                            Some(t) => format!("event: {}\ndata: {e}\n\n", t.as_str().unwrap()),
                            None => format!("data: {e}\n\n"),
                        })
                        .collect()
                };
                let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ntransfer-encoding: chunked\r\n\r\n";
                match script(n, &body) {
                    R::Status(c, v) => {
                        let v = v.to_string();
                        let r = format!("HTTP/1.1 {c} X\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{v}", v.len());
                        s.write_all(r.as_bytes()).await.unwrap();
                    }
                    R::Sse(e) => {
                        let mut t = sse(&e);
                        if body["max_tokens"].is_null() || body["stream_options"].is_object() {
                            t.push_str("data: [DONE]\n\n");
                        }
                        s.write_all(head.as_bytes()).await.unwrap();
                        // Pedaços de 7 bytes: parte linhas e acentos no meio, como a rede faz.
                        for c in t.as_bytes().chunks(7) {
                            s.write_all(format!("{:x}\r\n", c.len()).as_bytes()).await.unwrap();
                            s.write_all(c).await.unwrap();
                            s.write_all(b"\r\n").await.unwrap();
                        }
                        s.write_all(b"0\r\n\r\n").await.unwrap();
                    }
                    R::Hang(e) | R::Drop(e) if e.is_empty() => {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                    r @ (R::Hang(_) | R::Drop(_)) => {
                        let (e, hang) = match r {
                            R::Hang(e) => (e, true),
                            R::Drop(e) => (e, false),
                            _ => unreachable!(),
                        };
                        let t = sse(&e);
                        s.write_all(format!("{head}{:x}\r\n{t}\r\n", t.len()).as_bytes()).await.unwrap();
                        s.flush().await.unwrap();
                        tokio::time::sleep(Duration::from_millis(if hang { 60_000 } else { 100 })).await;
                    }
                }
            });
        }
    });
    (url, bodies)
}

fn is_front(body: &Value) -> bool {
    body["tools"].to_string().contains("start_work")
}
fn begin(title: &str) -> R {
    claude("", &[("start_work", json!({"say": "Bora! Já comecei aqui.", "title": title, "brief": "O que ele pediu."}))])
}
/// A conversa só abre o trabalho; o roteiro e os pedidos guardados são do trabalho.
async fn worker(script: impl Fn(usize, &Value) -> R + Send + Sync + 'static) -> (String, Bodies) {
    let seen: Bodies = Default::default();
    let kept = seen.clone();
    let (url, _) = server(move |_, body| {
        if is_front(body) {
            return begin("Fazer o pedido");
        }
        let n = {
            let mut b = kept.lock().unwrap();
            b.push(body.clone());
            b.len() - 1
        };
        script(n, body)
    })
    .await;
    (url, seen)
}

fn claude_start() -> Value {
    json!({"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-6","content":[],
        "stop_reason":null,"stop_sequence":null,"stop_details":null,"container":null,
        "usage":{"input_tokens":100,"output_tokens":1,"cache_creation_input_tokens":200,"cache_read_input_tokens":300,
                 "cache_creation":null,"inference_geo":null,"output_tokens_details":null,"server_tool_use":null,"service_tier":"standard","speed":null}}})
}
/// Monta uma resposta no formato da Anthropic: texto e/ou ferramentas.
fn claude(text: &str, tools: &[(&str, Value)]) -> R {
    let mut e = vec![claude_start()];
    let mut i = 0;
    e.push(json!({"type":"content_block_start","index":i,"content_block":{"type":"thinking","thinking":"","signature":""}}));
    e.push(json!({"type":"content_block_delta","index":i,"delta":{"type":"signature_delta","signature":"assinatura=="}}));
    e.push(json!({"type":"content_block_stop","index":i}));
    if !text.is_empty() {
        i += 1;
        e.push(json!({"type":"content_block_start","index":i,"content_block":{"type":"text","text":"","citations":null}}));
        e.push(json!({"type":"content_block_delta","index":i,"delta":{"type":"text_delta","text":text}}));
        e.push(json!({"type":"content_block_stop","index":i}));
    }
    for (n, input) in tools {
        i += 1;
        e.push(json!({"type":"content_block_start","index":i,"content_block":{"type":"tool_use","id":format!("toolu_{i}"),"name":n,"input":{},"caller":{"type":"direct"}}}));
        for part in input.to_string().chars().collect::<Vec<_>>().chunks(20) {
            e.push(json!({"type":"content_block_delta","index":i,"delta":{"type":"input_json_delta","partial_json":part.iter().collect::<String>()}}));
        }
        e.push(json!({"type":"content_block_stop","index":i}));
    }
    let stop = if tools.is_empty() { "end_turn" } else { "tool_use" };
    e.push(json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null,"stop_details":null,"container":null},
        "usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":200,"cache_read_input_tokens":300,"output_tokens_details":null,"server_tool_use":null}}));
    e.push(json!({"type":"message_stop"}));
    R::Sse(e)
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Event>>>);
impl EventSink for Log {
    fn emit(&self, e: Event) {
        self.0.lock().unwrap().push(e);
    }
}

struct App {
    e: Arc<Engine>,
    log: Log,
}

fn open(dir: &Path) -> App {
    open_db(dir, "lumna.db")
}

/// Outro banco sobre a mesma pasta de projetos: é o que sobra depois de reinstalar o app.
fn open_db(dir: &Path, db: &str) -> App {
    let log = Log::default();
    let e = Engine::new(
        &dir.join(db),
        dir.join("projetos"),
        Box::new(MemorySecrets::default()),
        Box::new(log.clone()),
        tokio::runtime::Handle::current(),
    )
    .unwrap();
    App { e, log }
}

impl App {
    fn call(&self, cmd: &str, a: Value) -> Value {
        dispatch(&self.e, cmd, &a).unwrap_or_else(|x| panic!("{cmd}: {x}"))
    }
    fn setup(&self, url: &str) {
        let p = self.call("boot", json!({}))["providers"][0].clone();
        self.call("provider_save", json!({"provider": {"id": p["id"], "name": "Teste", "kind": "anthropic", "base_url": url}, "key": "sk-teste"}));
    }
    fn setup_openai(&self, url: &str) {
        let p = self.call("provider_save", json!({"provider": {"id": "", "name": "Compat", "kind": "openai", "base_url": url}, "key": "k"}));
        let m = self.call("model_save", json!({"model": {"id": "", "provider_id": p["id"], "name": "modelo-x", "price_in": 1.0, "price_out": 2.0,
            "price_cache_read": 0.5, "price_cache_write": 1.0, "max_output": 8000, "reasoning": false}}));
        for mut pr in self.call("boot", json!({}))["profiles"].as_array().unwrap().clone() {
            pr["model_id"] = m["id"].clone();
            self.call("profile_save", json!({"profile": pr}));
        }
    }
    fn conversation(&self, project: &Value) -> String {
        self.call("conversation_create", json!({"project_id": project["id"]}))["id"].as_str().unwrap().into()
    }
    fn profile(&self, key: &str) -> Value {
        self.call("boot", json!({}))["profiles"].as_array().unwrap().iter().find(|p| p["key"] == key).unwrap()["id"].clone()
    }
    fn send(&self, conv: &str, text: &str) -> String {
        self.call("send", json!({"conversation_id": conv, "text": text, "profile_id": self.profile("chat")}))["id"].as_str().unwrap().into()
    }
    async fn wait(&self, conv: &str, task: &str) -> Value {
        for _ in 0..1200 {
            let c = self.call("conversation_open", json!({"id": conv}));
            let t = c["tasks"].as_array().unwrap().iter().find(|t| t["id"] == task).unwrap().clone();
            if t["status"] != "running" {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("a tarefa não terminou");
    }
    /// Manda a mensagem, espera a conversa responder e devolve o trabalho que ela abriu.
    async fn send_work(&self, conv: &str, text: &str) -> String {
        let front = self.send(conv, text);
        assert_eq!(self.wait(conv, &front).await["status"], "done");
        let c = self.call("conversation_open", json!({"id": conv}));
        let w = c["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).expect("nenhum trabalho começou").clone();
        w["id"].as_str().unwrap().into()
    }
    fn reply(&self, task: &str) -> String {
        self.e.db.reply(task).unwrap().text
    }
}

fn last_user(body: &Value) -> String {
    body["messages"].as_array().unwrap().last().unwrap().to_string()
}

/// O critério "pronto quando" do projeto: criar projeto, pedir arquivo, fechar, reabrir, "onde paramos?".
#[tokio::test(flavor = "multi_thread")]
async fn onde_paramos_depois_de_reabrir() {
    let (url, bodies) = server(|_, body| {
        let last = last_user(body);
        if is_front(body) && !last.contains("onde paramos?") {
            return begin("Escrever o capítulo 1");
        }
        if last.contains("onde paramos?") {
            // O modelo simulado só sabe responder se a memória chegou no pedido.
            let ok = last.contains("Próximo: capítulo 2, a chegada ao farol") && last.contains("capitulos/01.md") && last.contains("Capítulo 1 escrito");
            return claude(if ok { "Paramos no fim do capítulo 1. Agora vem o farol." } else { "Não sei." }, &[]);
        }
        if last.contains("tool_result") {
            return claude("Capítulo 1 no arquivo capitulos/01.md. Bora pro 2?", &[]);
        }
        claude("Bora!", &[
            ("write_file", json!({"path": "capitulos/01.md", "content": "# Capítulo 1\n\nA maré subiu antes do sol, e Lívia já estava acordada."})),
            ("save_records", json!({"records": [{"story": "O Farol", "kind": "personagem", "name": "Lívia", "content": "Faroleira, 31 anos."}]})),
            ("update_memory", json!({"status": "Capítulo 1 pronto", "where_stopped": "Próximo: capítulo 2, a chegada ao farol", "done": ["Capítulo 1 escrito"], "pending": ["Capítulo 2"]})),
        ])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let pid;
    {
        let app = open(dir.path());
        app.setup(&url);
        let p = app.call("project_create", json!({"name": "O Farol", "instructions": "Romance no litoral"}));
        pid = p["id"].clone();
        let c = app.conversation(&p);
        let t = app.send_work(&c, "manda ver no cap 1").await;
        let t = app.wait(&c, &t).await;
        assert_eq!(t["status"], "done", "{t}");
        assert_eq!(t["warning"], Value::Null);
        let text = std::fs::read_to_string(dir.path().join("projetos/O Farol/capitulos/01.md")).unwrap();
        assert!(text.contains("Lívia já estava acordada"));
        // Duas voltas, cada uma: 100 entrada, 200 escrita em cache, 300 lida do cache, 50 saída.
        let want = 2.0 * (100.0 * 4.0 + 50.0 * 20.0 + 300.0 * 0.2 + 200.0 * 5.0) / 1e6;
        assert!((t["cost_usd"].as_f64().unwrap() - want).abs() < 1e-9, "{t}");
        // Na conversa: pedido, resposta na hora, trabalho e, no fim, o aviso de pronto.
        let c = app.call("conversation_open", json!({"id": c}));
        let m: Vec<_> = c["messages"].as_array().unwrap().iter().map(|m| (m["role"].as_str().unwrap(), m["text"].as_str().unwrap())).collect();
        assert_eq!(m.iter().map(|m| m.0).collect::<Vec<_>>(), ["user", "assistant", "work", "assistant"]);
        assert_eq!(m[1].1, "Bora! Já comecei aqui.");
        assert_eq!(m[3].1, "Capítulo 1 no arquivo capitulos/01.md. Bora pro 2?");
    }
    // Reabrir: motor e banco novos, conversa nova, nada em memória do processo.
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&json!({"id": pid}));
    let t = app.send(&c, "onde paramos?");
    assert_eq!(app.wait(&c, &t).await["status"], "done");
    assert_eq!(app.reply(&t), "Paramos no fim do capítulo 1. Agora vem o farol.");
    assert_eq!(app.call("project_open", json!({"id": pid}))["records"][0]["name"], "Lívia");

    let b = bodies.lock().unwrap();
    // Dentro da tarefa o histórico só cresce, e o bloco de raciocínio volta intacto.
    let (a, z) = (b[1]["messages"].as_array().unwrap(), b[2]["messages"].as_array().unwrap());
    let strip = |v: &Value| v.to_string().replace(",\"cache_control\":{\"type\":\"ephemeral\"}", "").replace("\"cache_control\":{\"type\":\"ephemeral\"},", "");
    for (a, z) in a.iter().zip(z) {
        assert_eq!(strip(a), strip(z));
    }
    assert_eq!(b[1]["system"], b[2]["system"]);
    assert_eq!(z[a.len()]["content"][0]["signature"], "assinatura==");
    assert!(b[0]["system"].to_string().contains("Romance no litoral"));
    // Em um projeto a conversa pensa um pouco mais do que no Chat, para agir e não só responder.
    assert_eq!(b[0]["output_config"]["effort"], "medium");
}

#[tokio::test(flavor = "multi_thread")]
async fn nao_aceita_dizer_que_fez_sem_fazer() {
    let (url, bodies) = worker(|n, _| match n {
        0 => claude("Prontinho, escrevi o capítulo 1 todinho!", &[]),
        1 => claude("", &[("write_file", json!({"path": "cap1.md", "content": "Texto de verdade."}))]),
        2 => claude("Gravei em cap1.md.", &[]),
        3 => claude("", &[("update_memory", json!({"where_stopped": "cap 1 pronto"}))]),
        _ => claude("Agora sim, tudo em dia.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let p = app.call("project_create", json!({"name": "P"}));
    let c = app.conversation(&p);
    let t = app.send_work(&c, "faz o cap 1").await;
    let t = app.wait(&c, &t).await;
    assert_eq!(t["status"], "done");
    assert_eq!(t["warning"], Value::Null);
    assert!(dir.path().join("projetos/P/cap1.md").exists());
    let shown = app.reply(t["id"].as_str().unwrap());
    assert!(!shown.contains("todinho"), "a mentira não pode ficar na tela: {shown}");
    let b = bodies.lock().unwrap();
    assert!(last_user(&b[1]).contains("nenhuma gravação verificada"));
    assert!(last_user(&b[3]).contains("Chame update_memory"));
}

#[tokio::test(flavor = "multi_thread")]
async fn mentira_teimosa_vira_aviso() {
    let (url, _) = server(|_, _| claude("Já salvei tudo!", &[])).await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let t = app.send(&c, "salva aí");
    let t = app.wait(&c, &t).await;
    assert!(t["warning"].as_str().unwrap().contains("nenhuma gravação verificada"));
}

#[tokio::test(flavor = "multi_thread")]
async fn um_arquivo_nao_prova_os_tres_esperados() {
    let expected = json!(["historia/capitulo-01.md", "historia/biblia-do-mundo.md", "historia/status-do-projeto.md"]);
    let (url, bodies) = server(move |n, _| match n {
        0 => claude("", &[("start_work", json!({
            "say": "Bora! Já comecei aqui.",
            "title": "Criar a estrutura da história",
            "brief": "Crie o capítulo, a bíblia do mundo e o status do projeto.",
            "expected_files": expected.clone()
        }))]),
        1 => claude("", &[
            ("write_file", json!({"path": "historia/capitulo-01.md", "content": "# Capítulo 1\n\nA maré subiu."})),
            ("update_memory", json!({"where_stopped": "Capítulo 1 criado."})),
        ]),
        2 => claude("Criei os três arquivos: historia/capitulo-01.md, historia/biblia-do-mundo.md e historia/status-do-projeto.md. Atualizei a memória.", &[]),
        3 => claude("", &[
            ("write_file", json!({"path": "historia/biblia-do-mundo.md", "content": "# Bíblia do mundo\n\nRegras da história."})),
            ("write_file", json!({"path": "historia/status-do-projeto.md", "content": "# Status\n\nCapítulo 1 pronto."})),
            ("update_memory", json!({"where_stopped": "Estrutura criada."})),
        ]),
        _ => claude("Agora sim: criei os três arquivos e atualizei a memória.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let p = app.call("project_create", json!({"name": "P"}));
    let c = app.conversation(&p);
    let front = app.send(&c, "cria a estrutura da história");
    assert_eq!(app.wait(&c, &front).await["status"], "done");
    let open = app.call("conversation_open", json!({"id": c}));
    let work = open["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).expect("nenhum trabalho começou").clone();
    assert!(work["request"].as_str().unwrap().contains("[Arquivos esperados]"), "{work}");
    let t = app.wait(&c, work["id"].as_str().unwrap()).await;
    assert_eq!(t["status"], "done", "{t}");
    assert_eq!(t["warning"], Value::Null);
    for path in ["historia/capitulo-01.md", "historia/biblia-do-mundo.md", "historia/status-do-projeto.md"] {
        assert!(dir.path().join("projetos/P").join(path).exists(), "faltou {path}");
    }
    let b = bodies.lock().unwrap();
    let nudge = last_user(&b[3]);
    assert!(nudge.contains("biblia-do-mundo.md") && nudge.contains("status-do-projeto.md"), "{nudge}");
    assert!(nudge.contains("só 1 gravação"), "{nudge}");
}

#[tokio::test(flavor = "multi_thread")]
async fn silencio_estoura_o_tempo_e_retoma() {
    let (url, bodies) = server(|n, _| match n {
        0 => claude("", &[("list_files", json!({}))]),
        1..=3 => R::Hang(vec![claude_start()]),
        _ => claude("Voltei e terminei.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    app.e.db.set_setting("idle_secs", "1").unwrap();
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let id = app.send(&c, "olha a pasta");
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "failed");
    assert!(t["error"].as_str().unwrap().contains("1 segundos sem mandar nada"), "{t}");
    app.call("task_resume", json!({"id": id}));
    assert_eq!(app.wait(&c, &id).await["status"], "done");
    assert_eq!(app.reply(&id), "Voltei e terminei.");
    let b = bodies.lock().unwrap();
    assert!(last_user(&b[4]).contains("tool_result"), "retomou do passo salvo, sem refazer a ferramenta");
}

#[tokio::test(flavor = "multi_thread")]
async fn erro_real_do_provedor_aparece() {
    let (url, bodies) = server(|_, _| R::Status(401, json!({"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"},"request_id":"req_9"}))).await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let id = app.send(&c, "oi");
    let t = app.wait(&c, &id).await;
    let e = t["error"].as_str().unwrap();
    assert!(e.contains("401") && e.contains("invalid x-api-key") && e.contains("Confira a chave"), "{e}");
    assert_eq!(bodies.lock().unwrap().len(), 1, "erro de chave não se repete");
}

#[tokio::test(flavor = "multi_thread")]
async fn app_morto_no_meio_retoma_do_passo_salvo() {
    let (url, bodies) = worker(|n, _| match n {
        0 => claude("", &[("write_file", json!({"path": "a.md", "content": "um"}))]),
        1 => R::Hang(vec![claude_start()]),
        2 => claude("", &[("update_memory", json!({"status": "a.md feito"}))]),
        _ => claude("Terminei o que faltava.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let (c, id);
    {
        let app = open(dir.path());
        app.setup(&url);
        c = app.conversation(&app.call("project_create", json!({"name": "P"})));
        id = app.send_work(&c, "faz o a.md").await;
        while bodies.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    // Abre outro motor no mesmo banco, como um processo novo depois de o sistema matar o app.
    let app = open(dir.path());
    app.setup(&url);
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "interrupted");
    app.call("task_resume", json!({"id": id}));
    assert_eq!(app.wait(&c, &id).await["status"], "done");
    let b = bodies.lock().unwrap();
    assert!(last_user(&b[2]).contains("Criado: 1 palavras"));
}

#[tokio::test(flavor = "multi_thread")]
async fn pausa_no_limite_e_continua_com_permissao() {
    let (url, bodies) = server(|n, _| if n == 0 { claude("", &[("read_file", json!({"path": "grande.md"}))]) } else { claude("Fim.", &[]) }).await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    // A primeira volta cabe no limite. O arquivo lido deixa a segunda cara demais.
    app.call("settings_save", json!({"task_limit_usd": 0.055, "idle_secs": 30}));
    let p = app.call("project_create", json!({"name": "P"}));
    app.call("file_write", json!({"project_id": p["id"], "path": "grande.md", "content": "a".repeat(20_000)}));
    let c = app.conversation(&p);
    let id = app.send(&c, "olha");
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "paused_budget", "{t}");
    assert_eq!(bodies.lock().unwrap().len(), 1, "a segunda volta nem foi pedida");
    assert!(t["cost_usd"].as_f64().unwrap() <= 0.055);
    app.call("task_resume", json!({"id": id, "extra_usd": 0.5}));
    assert_eq!(app.wait(&c, &id).await["status"], "done");
}

fn oa(delta: Value, finish: Value) -> Value {
    json!({"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":delta,"finish_reason":finish}]})
}

#[tokio::test(flavor = "multi_thread")]
async fn compativel_com_openai() {
    let (url, bodies) = server(|n, _| match n {
        0 => R::Sse(vec![
            oa(json!({"tool_calls":[{"index":0,"id":"w1","function":{"name":"start_work","arguments":"{\"say\":\"Já vou, coração.\",\"title\":\"Criar a.md\",\"brief\":\"olá\"}"}}]}), Value::Null),
            oa(json!({}), json!("tool_calls")),
        ]),
        1 => R::Sse(vec![
            oa(json!({"role":"assistant","content":"Já vou, "}), Value::Null),
            oa(json!({"content":"coração."}), Value::Null),
            oa(json!({"tool_calls":[{"index":0,"id":"x1","function":{"name":"write_file","arguments":"{\"path\":\"a.md\","}}]}), Value::Null),
            oa(json!({"tool_calls":[{"index":0,"function":{"arguments":"\"content\":\"olá, avó\"}"}}]}), Value::Null),
            oa(json!({"tool_calls":[{"index":1,"id":"x2","function":{"name":"update_memory","arguments":"{\"status\":\"ok\"}"}}]}), Value::Null),
            oa(json!({}), json!("tool_calls")),
            json!({"choices":[],"usage":{"prompt_tokens":1000,"completion_tokens":100,"prompt_tokens_details":{"cached_tokens":400}}}),
        ]),
        2 => R::Drop(vec![oa(json!({"content":"meia resp"}), Value::Null)]),
        _ => R::Sse(vec![oa(json!({"content":"Feito."}), json!("stop"))]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup_openai(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let front = app.send(&c, "cria a.md");
    app.wait(&c, &front).await;
    assert_eq!(app.reply(&front), "Já vou, coração.");
    let c0 = app.call("conversation_open", json!({"id": c}));
    let id = c0["tasks"][1]["id"].as_str().unwrap().to_string();
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "done", "{t}");
    assert_eq!(app.reply(&id), "Feito.", "a meia resposta foi descartada");
    assert_eq!(std::fs::read_to_string(dir.path().join("projetos/P/a.md")).unwrap(), "olá, avó");
    let b = bodies.lock().unwrap();
    assert_eq!(b.len(), 4);
    assert_eq!(b[2]["messages"].as_array().unwrap().last().unwrap()["tool_call_id"], "x2");
}

/// O Gemini manda as ferramentas sem índice, com uma assinatura que precisa voltar, e às vezes responde vazio.
#[tokio::test(flavor = "multi_thread")]
async fn gemini_com_duas_ferramentas_na_mesma_resposta() {
    let (url, bodies) = server(|n, body| match n {
        0 => R::Sse(vec![oa(json!({}), json!("stop"))]),
        1 => R::Sse(vec![
            oa(json!({"content":"Bora, vou montar."}), Value::Null),
            oa(json!({"tool_calls":[{"id":"0","type":"function","extra_content":{"google":{"thought_signature":"ASSINA"}},"function":{"name":"make_workspace","arguments":"{\"name\":\"Escolhas\",\"instructions\":\"Um app.\"}"}}]}), Value::Null),
            oa(json!({"tool_calls":[{"id":"0","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"nada.md\"}"}}]}), json!("tool_calls")),
        ]),
        2 => R::Sse(vec![oa(json!({"tool_calls":[{"id":"q","function":{"name":"read_file","arguments":"{quebrado"}}]}), json!("tool_calls"))]),
        _ if body["messages"].as_array().unwrap().iter().all(|m| m["tool_calls"].as_array().into_iter().flatten().all(|c| serde_json::from_str::<Value>(c["function"]["arguments"].as_str().unwrap()).unwrap().is_object())) =>
            R::Sse(vec![oa(json!({"content":"Tudo certo por aqui."}), json!("stop"))]),
        _ => R::Sse(vec![oa(json!({"content":"argumento inválido"}), json!("stop"))]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup_openai(&url);
    let c = app.call("chat_create", json!({"title": "Oi"}))["conversation"]["id"].as_str().unwrap().to_string();
    let id = app.send(&c, "faz um app de escolhas");
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "done", "{t}");
    assert!(app.reply(&id).ends_with("Tudo certo por aqui."), "{}", app.reply(&id));
    let b = bodies.lock().unwrap();
    let msgs = b[2]["messages"].as_array().unwrap();
    let calls = msgs.iter().find_map(|m| m["tool_calls"].as_array()).unwrap();
    assert_eq!((calls.len(), &calls[0]["function"]["name"], &calls[1]["function"]["name"]), (2, &json!("make_workspace"), &json!("read_file")));
    assert_eq!(calls[0]["extra_content"]["google"]["thought_signature"], "ASSINA");
    assert!(calls[1]["extra_content"].is_null() && calls[0]["id"] != calls[1]["id"]);
    assert!(app.call("boot", json!({}))["projects"].as_array().unwrap().iter().any(|p| p["name"] == "Escolhas"), "a primeira ferramenta rodou");
}

#[tokio::test(flavor = "multi_thread")]
async fn duas_tarefas_ao_mesmo_tempo() {
    let (url, _) = server(|_, body| {
        if last_user(body).contains("\"text\":\"tarefa demorada\"") { R::Hang(vec![claude_start()]) } else { claude("Tô aqui, pode falar.", &[]) }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let slow = app.send(&c, "tarefa demorada");
    let fast = app.send(&c, "oi, tá aí?");
    assert_eq!(app.wait(&c, &fast).await["status"], "done");
    assert_eq!(app.e.db.task(&slow).unwrap().status, "running");
    app.call("task_stop", json!({"id": slow}));
    assert_eq!(app.wait(&c, &slow).await["status"], "stopped");
}

#[tokio::test(flavor = "multi_thread")]
async fn arquivo_base_grande_precisa_ser_lido() {
    let (url, _) = worker(|n, _| match n {
        0 => claude("", &[("write_file", json!({"path": "cap2.md", "content": "x"}))]),
        1 => claude("", &[("read_file", json!({"path": "biblia.md"}))]),
        2 => claude("", &[("read_file", json!({"path": "biblia.md", "offset": 60000}))]),
        3 => claude("", &[("write_file", json!({"path": "cap2.md", "content": "x"})), ("update_memory", json!({"status": "s"}))]),
        _ => claude("Feito.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    app.call("settings_save", json!({"task_limit_usd": 5.0, "idle_secs": 30}));
    let p = app.call("project_create", json!({"name": "P"}));
    app.call("file_write", json!({"project_id": p["id"], "path": "biblia.md", "content": "a".repeat(70_000)}));
    app.call("file_base", json!({"project_id": p["id"], "path": "biblia.md", "on": true}));
    let c = app.conversation(&p);
    let id = app.send_work(&c, "faz o 2").await;
    app.wait(&c, &id).await;
    let a = app.e.db.actions(&id).unwrap();
    assert!(!a[0].ok && a[0].detail.contains("biblia.md"));
    assert!(a[3].ok);
}

#[tokio::test]
async fn chave_nao_vaza_e_nao_muda_de_endereco() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup("http://a.exemplo");
    let boot = app.call("boot", json!({}));
    assert!(!boot.to_string().contains("sk-teste"));
    let id = &boot["providers"][0]["id"];
    let r = dispatch(&app.e, "provider_save", &json!({"provider": {"id": id, "name": "x", "kind": "anthropic", "base_url": "http://outro"}}));
    assert!(r.is_err());
    for f in std::fs::read_dir(dir.path()).unwrap().flatten().filter(|f| f.path().is_file()) {
        let raw = std::fs::read(f.path()).unwrap();
        assert!(!raw.windows(8).any(|w| w == b"sk-teste"), "chave no banco");
    }
    assert!(app.e.db.change_count().unwrap() > 0, "diário de mudanças ativo");
}

/// O pedido do Eric: ela responde na hora, continua conversando e só depois avisa que ficou pronto.
#[tokio::test(flavor = "multi_thread")]
async fn responde_antes_e_conversa_durante_o_trabalho() {
    let (url, bodies) = server(|_, body| {
        let last = last_user(body);
        if is_front(body) {
            if last.contains("deixa ela ruiva") {
                let code = last.split("trabalho ").nth(1).unwrap().split(' ').next().unwrap().to_string();
                return claude("", &[("adjust_work", json!({"say": "Ruiva, anotado!", "work": code, "note": "A Lívia é ruiva"}))]);
            }
            return if last.contains("e aí, tudo bem?") { claude("Tudo ótimo, e contigo?", &[]) } else { begin("Capítulo 1") };
        }
        if last.contains("Recado dele") {
            return claude("", &[("write_file", json!({"path": "cap1.md", "content": "Lívia, ruiva."})), ("update_memory", json!({"status": "ok"}))]);
        }
        if last.contains("tool_result") && last.contains("cap1.md: ") {
            return claude("Pronto, a Lívia ruiva está em cap1.md.", &[]);
        }
        // Fica olhando a pasta até o recado chegar, como um trabalho demorado.
        std::thread::sleep(Duration::from_millis(100));
        claude("", &[("list_files", json!({}))])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    app.call("settings_save", json!({"task_limit_usd": 5.0, "idle_secs": 30}));
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let work = app.send_work(&c, "faz o cap 1").await;
    assert!(!app.log.0.lock().unwrap().iter().any(|e| matches!(e, Event::Task { task } if task.id == work && task.status == "done")));
    let running = || app.e.db.task(&work).unwrap().status == "running";
    assert!(running(), "respondeu antes de o arquivo existir");
    let chat = app.send(&c, "e aí, tudo bem?");
    app.wait(&c, &chat).await;
    assert_eq!(app.reply(&chat), "Tudo ótimo, e contigo?");
    assert!(app.log.0.lock().unwrap().iter().any(|e| matches!(e, Event::Delta { task_id, .. } if *task_id == chat)), "texto em streaming");
    assert!(running());
    let note = app.send(&c, "deixa ela ruiva");
    app.wait(&c, &note).await;
    assert_eq!(app.reply(&note), "Ruiva, anotado!");
    assert_eq!(app.wait(&c, &work).await["status"], "done");
    assert_eq!(std::fs::read_to_string(dir.path().join("projetos/P/cap1.md")).unwrap(), "Lívia, ruiva.");
    let open = app.call("conversation_open", json!({"id": c}));
    assert_eq!(open["messages"].as_array().unwrap().last().unwrap()["text"], "Pronto, a Lívia ruiva está em cap1.md.");
    let b = bodies.lock().unwrap();
    assert_eq!(b.iter().filter(|b| is_front(b)).count(), 3, "cada resposta da conversa custa uma chamada só");
}

#[tokio::test(flavor = "multi_thread")]
async fn prometer_sem_comecar_nao_passa() {
    let (url, _) = server(|n, body| match n {
        0 => claude("Deixa comigo, já vou escrever!", &[]),
        1 => begin("Capítulo 1"),
        _ if is_front(body) => claude("?", &[]),
        _ => claude("Não consegui decidir o tema.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    app.send_work(&c, "faz o cap 1").await;
}

/// Modelo que só promete: o app avisa uma vez e depois faz por ela.
#[tokio::test(flavor = "multi_thread")]
async fn o_app_comeca_o_que_ela_so_prometeu() {
    let (url, bodies) = server(|_, body| {
        if is_front(body) {
            return claude(if body["messages"].to_string().contains("isso em projeto") { "Vou transformar em projeto agora mesmo!" } else { "Perfeito, vou preparar isso agora!" }, &[]);
        }
        claude("Vou criar os arquivos agora.", &[])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let front = app.send(&c, "monta a tela de login");
    app.wait(&c, &front).await;
    let find = |c: &str, front: &str| app.call("conversation_open", json!({"id": c}))["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front).cloned();
    let w = find(&c, &front).expect("o app não começou por ela");
    assert!(w["request"].as_str().unwrap().contains("monta a tela de login") && w["request"].as_str().unwrap().contains("vou preparar isso"));
    // O trabalho que também só promete não aparece como pronto.
    let w = app.wait(&c, w["id"].as_str().unwrap()).await;
    assert_eq!(w["status"], "failed", "{w}");
    assert!(w["error"].as_str().unwrap().contains("sem gravar nada"));
    // No Chat, pedir projeto termina em projeto, na área dele.
    let c = app.call("chat_create", json!({"title": "ideia do farol"}))["conversation"]["id"].as_str().unwrap().to_string();
    let front = app.send(&c, "transforma isso em projeto");
    app.wait(&c, &front).await;
    let p = app.call("boot", json!({}))["projects"].as_array().unwrap().iter().find(|p| p["name"] == "ideia do farol").unwrap().clone();
    assert_eq!(p["kind"], "projeto");
    assert!(app.log.0.lock().unwrap().iter().any(|e| matches!(e, Event::Project { .. })), "a tela precisa ir junto");
    assert!(find(&c, &front).is_none(), "virar projeto não inventa trabalho");
    assert_eq!(bodies.lock().unwrap().iter().filter(|b| is_front(b)).count(), 4, "um aviso só para cada promessa");
}

/// Fala atrás de fala não chega nele sem ela desenvolver antes.
#[tokio::test(flavor = "multi_thread")]
async fn fala_corrida_volta_para_virar_cena() {
    const RUSHED: &str = include_str!("falas-corridas.md");
    const SCENE: &str = include_str!("cena-desenvolvida.md");
    let mem = ("update_memory", json!({"where_stopped": "Capítulo 1 pronto."}));
    let (url, bodies) = worker(move |n, _| match n {
        0 => claude("", &[("write_file", json!({"path": "cap1.md", "content": RUSHED})), mem.clone()]),
        1 => claude("Capítulo pronto, corrido mesmo.", &[]),
        2 => claude("", &[("write_file", json!({"path": "cap1.md", "content": SCENE}))]),
        _ => claude("O capítulo 1 está em cap1.md.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let w = app.send_work(&c, "escreve o capítulo 1").await;
    let t = app.wait(&c, &w).await;
    assert_eq!((t["status"].as_str(), t["warning"].as_str().unwrap_or("")), (Some("done"), ""), "{t}");
    assert_eq!(app.reply(&w), "O capítulo 1 está em cap1.md.", "o primeiro aviso não vale mais");
    {
        let b = bodies.lock().unwrap();
        assert_eq!(b.len(), 4, "sem volta extra pela memória, que já estava em dia");
        let nudge = last_user(&b[2]);
        assert!(nudge.contains("cap1.md: 7 falas") && nudge.contains("cap1.md: 4 falas"), "{nudge}");
    }
}

/// Se ela insiste, o app não gira para sempre e conta a ele onde ficou corrido.
#[tokio::test(flavor = "multi_thread")]
async fn fala_corrida_teimosa_vira_aviso() {
    const RUSHED: &str = include_str!("falas-corridas.md");
    let (url, bodies) = worker(move |n, _| match n {
        0 => claude("", &[("write_file", json!({"path": "cap1.md", "content": RUSHED})), ("update_memory", json!({"where_stopped": "Cap 1."}))]),
        _ => claude("Está em cap1.md.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let w = app.send_work(&c, "escreve o capítulo 1").await;
    let t = app.wait(&c, &w).await;
    assert_eq!(t["status"], "done", "{t}");
    assert!(t["warning"].as_str().unwrap().contains("falas seguidas com pouca cena em cap1.md"), "{t}");
    assert_eq!(bodies.lock().unwrap().len(), 3);
}

/// Conversar não é um modo: a mesma conversa abre cada trabalho com a especialidade e o esforço dele.
#[tokio::test(flavor = "multi_thread")]
async fn ela_escolhe_a_especialidade_do_trabalho() {
    let (url, bodies) = server(|_, body| {
        if !is_front(body) {
            return claude("Não deu para decidir o tema.", &[]);
        }
        let mut call = json!({"say": "Bora! Já comecei.", "title": "Capítulo", "brief": "Escrever."});
        if last_user(body).split("</contexto_do_app>").last().unwrap().contains("escreve o capítulo") {
            call["specialty"] = json!("História");
        }
        claude("", &[("start_work", call)])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let run = |kind: &'static str, text: &'static str| {
        let (app, bodies) = (&app, &bodies);
        async move {
            bodies.lock().unwrap().clear();
            let c = app.conversation(&app.call("project_create", json!({"name": text, "kind": kind})));
            let front = app.send(&c, text);
            app.wait(&c, &front).await;
            let w = app.call("conversation_open", json!({"id": c}))["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).unwrap()["id"].as_str().unwrap().to_string();
            app.wait(&c, &w).await;
            let b = bodies.lock().unwrap().clone();
            let (front, work) = (b.iter().find(|b| is_front(b)).unwrap().clone(), b.iter().find(|b| !is_front(b)).unwrap().clone());
            (front, work)
        }
    };
    let (front, work) = run("projeto", "escreve o capítulo").await;
    assert!(!front["system"].to_string().contains("Sua especialidade agora"), "conversa não é modo");
    assert_eq!((front["output_config"]["effort"].as_str(), work["output_config"]["effort"].as_str()), (Some("medium"), Some("high")));
    assert!(work["system"].to_string().contains("Sua especialidade agora: História"));
    let (_, work) = run("code", "arruma o menu").await;
    assert!(work["system"].to_string().contains("Sua especialidade agora: Código"));
    // Sem escolher, o trabalho não herda a pressa da conversa.
    let (_, work) = run("projeto", "organiza as notas").await;
    assert_eq!(work["output_config"]["effort"], "high");
}

/// Transformar e começar na mesma resposta: o trabalho nasce em Projetos, não como entrega do Chat.
#[tokio::test(flavor = "multi_thread")]
async fn vira_projeto_e_ja_comeca() {
    let (url, _) = server(|_, body| {
        if !is_front(body) {
            return claude("Não deu para decidir as cores.", &[]);
        }
        if last_user(body).contains("tool_result") {
            return begin("Primeira tela");
        }
        claude("", &[("make_workspace", json!({"say": "Virou projeto! Já vou montar a primeira tela.", "name": "Farol", "instructions": "Um app de marés."}))])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let c = app.call("chat_create", json!({"title": "papo"}))["conversation"]["id"].as_str().unwrap().to_string();
    let front = app.send(&c, "transforma em projeto e começa");
    app.wait(&c, &front).await;
    let d = app.call("conversation_open", json!({"id": c}));
    let w = d["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).expect("prometeu a tela e não começou");
    assert_eq!(w["area"], "projetos");
}

#[tokio::test]
async fn pasta_do_projeto_e_o_espelho_do_app() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let p = app.call("project_create", json!({"name": "Contos"}));
    let (pid, root) = (p["id"].clone(), dir.path().join("projetos/Contos"));
    let open_p = || app.call("project_open", json!({"id": pid}));
    let rec = |story: &str, name: &str, content: &str| {
        app.call("record_save", json!({"record": {"id": "", "project_id": pid, "story": story, "kind": "personagem", "name": name, "content": content}}))
    };
    rec("O Farol", "Lívia", "Faroleira.");
    rec("O Relojoeiro", "Lívia", "Relojoeira.");
    app.call("memory_save", json!({"project_id": pid, "memory": {"work_instructions": "", "status": "Dois contos", "where_stopped": "No farol"}}));
    app.call("memory_item_save", json!({"item": {"id": "", "project_id": pid, "text": "Revisar", "done": false}}));
    assert_eq!(open_p()["sync_error"], Value::Null);
    let farol = root.join("Fichas/O Farol/personagem - Lívia.md");
    assert_eq!(std::fs::read_to_string(&farol).unwrap(), "Faroleira.\n");
    assert_eq!(std::fs::read_to_string(root.join("Fichas/O Relojoeiro/personagem - Lívia.md")).unwrap(), "Relojoeira.\n");

    // Edição, ficha nova e mudança de história feitas por fora, no explorador.
    std::fs::write(&farol, "Faroleira, 31 anos.").unwrap();
    std::fs::write(root.join("Fichas/O Farol/lugar - Farol.md"), "Torre branca.").unwrap();
    std::fs::rename(root.join("Fichas/O Relojoeiro"), root.join("Fichas/O Conserto")).unwrap();
    let mem = root.join("Memória do projeto.md");
    let text = std::fs::read_to_string(&mem).unwrap().replace("- [ ] Revisar", "- [x] Revisar\n- [ ] Capa").replace("No farol", "Na torre");
    std::fs::write(&mem, text).unwrap();
    let d = open_p();
    let recs: Vec<String> = d["records"].as_array().unwrap().iter()
        .map(|r| format!("{}/{}/{}: {}", r["story"].as_str().unwrap(), r["kind"].as_str().unwrap(), r["name"].as_str().unwrap(), r["content"].as_str().unwrap())).collect();
    assert_eq!(recs, ["O Conserto/personagem/Lívia: Relojoeira.", "O Farol/lugar/Farol: Torre branca.", "O Farol/personagem/Lívia: Faroleira, 31 anos."]);
    assert_eq!(d["memory"]["where_stopped"], "Na torre");
    assert_eq!(d["memory"]["status"], "Dois contos");
    let items: Vec<_> = d["items"].as_array().unwrap().iter().map(|i| (i["text"].as_str().unwrap(), i["done"].as_bool().unwrap())).collect();
    assert!(items.contains(&("Revisar", true)) && items.contains(&("Capa", false)) && items.len() == 2, "{items:?}");

    // Explorador do app: cria, move, renomeia e exclui, sem cobrir nada.
    let f = |cmd: &str, a: Value| { let mut a = a; a["project_id"] = pid.clone(); dispatch(&app.e, cmd, &a) };
    f("file_mkdir", json!({"path": "Rascunhos"})).unwrap();
    f("file_create", json!({"path": "nota.md"})).unwrap();
    assert!(f("file_create", json!({"path": "nota.md"})).is_err());
    f("file_base", json!({"path": "nota.md", "on": true})).unwrap();
    f("file_move", json!({"from": "nota.md", "to": "Rascunhos/ideia.md"})).unwrap();
    f("file_create", json!({"path": "outra.md"})).unwrap();
    assert!(f("file_move", json!({"from": "outra.md", "to": "Rascunhos/ideia.md"})).is_err(), "não cobre o que existe");
    assert!(f("file_move", json!({"from": "Rascunhos", "to": "Rascunhos/a"})).is_err());
    assert!(f("file_move", json!({"from": "outra.md", "to": "../fora.md"})).is_err());
    assert_eq!(open_p()["base_files"], json!(["Rascunhos/ideia.md"]));
    f("file_delete", json!({"path": "Fichas/O Farol/lugar - Farol.md"})).unwrap();
    assert!(f("file_delete", json!({"path": "Memória do projeto.md"})).is_err());
    let d = open_p();
    assert_eq!(d["records"].as_array().unwrap().len(), 2);
    assert!(d["dirs"].as_array().unwrap().contains(&json!("Rascunhos")));
    assert!(!root.join("Fichas/O Farol/lugar - Farol.md").exists());
}

/// Reinstalar o app: banco novo, a pasta de projetos continua lá.
#[tokio::test(flavor = "multi_thread")]
async fn projeto_volta_da_pasta_do_zip_e_da_mudanca_de_lugar() {
    let (url, _) = worker(|n, _| match n {
        0 => claude("", &[("write_file", json!({"path": "conto.md", "content": "Era terça."})), ("update_memory", json!({"where_stopped": "Falta o final"}))]),
        _ => claude("Está em conto.md.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("Documentos/Lumna");
    let (pid, zip);
    {
        let app = open(&dir.path().join("a"));
        app.setup(&url);
        let p = app.call("project_create", json!({"name": "Contos"}));
        pid = p["id"].clone();
        let c = app.conversation(&p);
        let w = app.send_work(&c, "faz um conto").await;
        app.wait(&c, &w).await;
        app.call("storage_use", json!({"dir": docs}));
        assert!(docs.join("Contos/conto.md").exists() && docs.join("Contos/Memória do projeto.md").exists());
        assert!(dir.path().join("a/projetos/Contos/conto.md").exists(), "a cópia antiga fica");
        zip = app.call("project_export", json!({"id": pid}));
    }
    let check = |app: &App, pid: &Value| {
        let d = app.call("project_open", json!({"id": pid}));
        assert_eq!(d["memory"]["where_stopped"], "Falta o final");
        let c = app.call("conversation_open", json!({"id": d["conversations"][0]["id"]}));
        assert_eq!(c["messages"].as_array().unwrap().last().unwrap()["text"], "Está em conto.md.");
        assert!(std::path::Path::new(d["folder"].as_str().unwrap()).join("conto.md").exists());
    };
    let app = open(&dir.path().join("b"));
    app.call("storage_use", json!({"dir": docs}));
    let list = app.call("boot", json!({}))["projects"].clone();
    assert_eq!(list.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).filter(|n| *n == "Contos").count(), 1, "{list}");
    check(&app, &pid);
    // Tirar da lista não pode trazer o projeto de volta na próxima abertura.
    let copy = app.call("project_import", json!({"name": "Contos", "base64": zip}));
    assert_ne!(copy["id"], pid);
    check(&app, &copy["id"]);
    app.call("project_delete", json!({"id": pid}));
    drop(app);
    let app = open(&dir.path().join("b"));
    app.call("storage_use", json!({"dir": docs}));
    assert!(!app.call("boot", json!({}))["projects"].to_string().contains(pid.as_str().unwrap()));
}

/// Quem atualiza por cima da primeira versão mantém o banco.
#[tokio::test]
async fn banco_da_primeira_versao_abre() {
    let dir = tempfile::tempdir().unwrap();
    open(dir.path()).call("project_create", json!({"name": "Antigo"}));
    let c = rusqlite::Connection::open(dir.path().join("lumna.db")).unwrap();
    let pid: String = c.query_row("SELECT id FROM projects", [], |r| r.get(0)).unwrap();
    c.execute_batch(&format!(
        "ALTER TABLE records DROP COLUMN story; ALTER TABLE projects DROP COLUMN kind; ALTER TABLE projects DROP COLUMN closed; ALTER TABLE tasks DROP COLUMN area; ALTER TABLE tasks DROP COLUMN tools; PRAGMA user_version=1;
         INSERT INTO records(id,project_id,kind,name,content) VALUES('r1','{pid}','lugar','Farol','Torre.');"
    )).unwrap();
    drop(c);
    let r = open(dir.path()).call("project_open", json!({"id": pid}))["records"][0].clone();
    assert_eq!((r["name"].as_str(), r["story"].as_str()), (Some("Farol"), Some("")));
}

/// O limite de fábrica subiu para US$ 2, inclusive para quem já tinha salvo o antigo sem mexer nele.
#[tokio::test]
async fn limite_antigo_de_fabrica_vira_dois_dolares() {
    let limit = |saved: Option<&str>, version: i64| {
        let dir = tempfile::tempdir().unwrap();
        drop(open(dir.path()));
        let c = rusqlite::Connection::open(dir.path().join("lumna.db")).unwrap();
        c.execute_batch("ALTER TABLE projects DROP COLUMN kind; ALTER TABLE projects DROP COLUMN closed; ALTER TABLE tasks DROP COLUMN area; ALTER TABLE tasks DROP COLUMN tools;").unwrap();
        c.pragma_update(None, "user_version", version).unwrap();
        if let Some(v) = saved {
            c.execute("INSERT INTO meta VALUES('task_limit_usd',?1)", [v]).unwrap();
        }
        drop(c);
        open(dir.path()).call("boot", json!({}))["task_limit_usd"].as_f64().unwrap()
    };
    assert_eq!(limit(None, 2), 2.0);
    assert_eq!(limit(Some("0.5"), 2), 2.0);
    assert_eq!(limit(Some("0.8"), 2), 0.8);
    // Depois da troca, 0,50 é escolha da pessoa e fica.
    assert_eq!(limit(Some("0.5"), 3), 0.5);
}

/// Importar usa o provedor de fábrica, repete sem duplicar, e a chave não chega ao modelo nem ao disco.
#[tokio::test]
async fn importa_provedor_e_esconde_a_chave() {
    const KEY: &str = "sk-ant-segredo-0123456789";
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let md = |k: &str| format!("- Nome: Minha Anthropic\n- Provedor: Anthropic\n- Chave de API: {k}\n");
    for k in ["sk-ant-velha-0123456789", KEY] {
        assert_eq!(app.call("providers_import", json!({"text": md(k)}))[0]["has_model"], true);
    }
    let boot = app.call("boot", json!({}));
    let ps = boot["providers"].as_array().unwrap();
    assert_eq!((ps.len(), ps[0]["name"].as_str(), ps[0]["has_key"].as_bool()), (1, Some("Minha Anthropic"), Some(true)));
    assert!(!boot.to_string().contains(KEY));
    // Um erro no segundo não deixa o primeiro pela metade.
    let bad = format!("Provedor: Venice\nChave: {KEY}\nProvedor: Zebra\nChave: {KEY}");
    assert!(dispatch(&app.e, "providers_import", &json!({"text": bad})).is_err());
    assert_eq!(app.call("boot", json!({}))["providers"].as_array().unwrap().len(), 1);
    // Outra conta no mesmo serviço entra ao lado, com os mesmos modelos.
    app.call("providers_import", json!({"text": "Nome: Trabalho\nProvedor: Anthropic\nChave: sk-ant-outra-0123456789"}));
    let boot = app.call("boot", json!({}));
    assert_eq!((boot["providers"].as_array().unwrap().len(), boot["models"].as_array().unwrap().len()), (2, 6));
    assert_eq!(app.e.secrets.get(ps[0]["id"].as_str().unwrap()).unwrap().as_deref(), Some(KEY));
    drop(app);
    for f in std::fs::read_dir(dir.path()).unwrap().flatten().filter(|f| f.path().is_file()) {
        assert!(!String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).contains("segredo"), "{:?}", f.path());
    }
}

/// Arquivo de provedor na pasta do projeto, alfinetado, lido, ou chave colada no chat: nada disso chega ao modelo.
#[tokio::test(flavor = "multi_thread")]
async fn chave_escrita_nao_chega_ao_modelo() {
    const KEY: &str = "sk-ant-segredo-0123456789";
    let (url, bodies) = server(|_, body| {
        if last_user(body).contains("tool_result") {
            return claude("Li.", &[]);
        }
        claude("", &[("read_file", json!({"path": "provedor.md"})), ("read_file", json!({"path": "solto.txt"}))])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let p = app.call("project_create", json!({"name": "P"}));
    let write = |path: &str, text: String| app.call("file_write", json!({"project_id": p["id"], "path": path, "content": text}));
    // A do arquivo de provedor nem foi cadastrada ainda; a solta é a que está no cofre.
    write("provedor.md", "Provedor: Venice\nChave: vn-naocadastrada-0123456789".into());
    write("solto.txt", format!("anotei aqui {KEY} e pronto"));
    for f in ["provedor.md", "solto.txt"] {
        app.call("file_base", json!({"project_id": p["id"], "path": f, "on": true}));
    }
    let boot = app.call("boot", json!({}));
    app.e.secrets.set(boot["providers"][0]["id"].as_str().unwrap(), KEY).unwrap();
    let c = app.conversation(&p);
    let t = app.send(&c, &format!("minha chave é {KEY}, lê os arquivos"));
    assert_eq!(app.wait(&c, &t).await["status"], "done");
    let sent = json!(*bodies.lock().unwrap()).to_string();
    assert!(sent.contains("anotei aqui [chave de API escondida pelo app] e pronto"), "{sent}");
    assert!(!sent.contains("segredo") && !sent.contains("naocadastrada"));
}

/// Área Chat: conversa solta com pasta própria, um trabalho só e zip limpo no fim.
#[tokio::test(flavor = "multi_thread")]
async fn conversa_solta_entrega_o_zip() {
    let (url, bodies) = server(|_, body| {
        let last = last_user(body);
        if is_front(body) && !last.contains("tool_result") {
            return claude("", &[
                ("start_work", json!({"say": "Bora!", "title": "Fazer a tela", "brief": "tela"})),
                ("start_work", json!({"say": "Bora!", "title": "Fazer o resto", "brief": "resto"})),
            ]);
        }
        if last.contains("tool_result") { claude("Pronto.", &[]) } else {
            claude("", &[("write_file", json!({"path": "index.html", "content": "<h1>oi</h1>"})), ("update_memory", json!({"status": "feito"}))])
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let made = app.call("chat_create", json!({"title": "faz uma calculadora: simples?"}));
    let (p, c) = (&made["project"], made["conversation"]["id"].as_str().unwrap());
    assert_eq!(p["kind"], "chat");
    let front = app.send(c, "faz uma calculadora: simples?");
    app.wait(c, &front).await;
    let open_c = app.call("conversation_open", json!({"id": c}));
    let works: Vec<_> = open_c["tasks"].as_array().unwrap().iter().filter(|t| t["parent_id"] == front.as_str()).collect();
    assert_eq!(works.len(), 1, "no Chat é um trabalho só");
    app.wait(c, works[0]["id"].as_str().unwrap()).await;
    let z = app.call("project_export", json!({"id": p["id"], "clean": true}));
    let z = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, z.as_str().unwrap()).unwrap();
    let z = zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap();
    assert_eq!(z.file_names().collect::<Vec<_>>(), ["index.html"]);
    let lib = app.call("library", json!({}));
    assert_eq!((lib.as_array().unwrap().len(), lib[0]["kind"].as_str()), (1, Some("app")));
    assert!(bodies.lock().unwrap()[0]["system"].to_string().contains("conversa solta"));
    // Reinstalar: a conversa solta volta como conversa solta.
    app.call("project_open", json!({"id": p["id"]}));
    let again = open_db(dir.path(), "novo.db").call("boot", json!({}))["projects"].clone();
    assert_eq!((again.as_array().unwrap().len(), again[0]["kind"].as_str()), (1, Some("chat")));
}

/// Área Code: o trabalho termina com um commit só do que ele gravou.
#[tokio::test(flavor = "multi_thread")]
async fn code_termina_em_commit() {
    let (url, _) = worker(|n, _| match n {
        0 => claude("", &[("edit_file", json!({"path": "app.js", "old_text": "1", "new_text": "2"})), ("update_memory", json!({"status": "ok"}))]),
        _ => claude("Troquei 1 por 2 em app.js.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let p = app.call("project_create", json!({"name": "App", "kind": "code"}));
    app.call("file_write", json!({"project_id": p["id"], "path": "app.js", "content": "const n = 1;\n"}));
    let c = app.conversation(&p);
    let front = app.call("send", json!({"conversation_id": c, "text": "troca", "profile_id": app.profile("code")}))["id"].as_str().unwrap().to_string();
    app.wait(&c, &front).await;
    let find = || app.call("conversation_open", json!({"id": c}));
    let w = find()["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(app.wait(&c, &w).await["area"], "code");
    let acts = find()["actions"].clone();
    let commit = acts.as_array().unwrap().iter().find(|a| a["tool"] == "commit").expect("sem commit");
    assert_eq!((commit["ok"].as_bool(), commit["detail"].as_str()), (Some(true), Some("1 arquivo(s), +1 -1")));
    let g = app.call("git_state", json!({"project_id": p["id"]}));
    assert_eq!(g["commits"].as_array().unwrap().len(), 2, "o ponto de partida e a mudança");
    assert_eq!(g["commits"][0]["body"], "Troquei 1 por 2 em app.js.");
    assert_eq!(g["dirty"], json!([]));
    let d = app.call("git_diff", json!({"project_id": p["id"], "id": commit["target"]}));
    assert_eq!(d[0]["path"], "app.js");
}

/// Code: pedido novo espera o anterior, aceita recado na fila e lê o projeto só quando começa.
#[tokio::test(flavor = "multi_thread")]
async fn code_faz_um_pedido_de_cada_vez() {
    let (url, _) = server(|_, body| {
        let last = last_user(body);
        let ask = last.split("</contexto_do_app>").last().unwrap().to_string();
        let code = |mark: &str| last.split(mark).next().unwrap().rsplit("trabalho ").next().unwrap().trim().to_string();
        if is_front(body) {
            if ask.contains("acrescenta") {
                return claude("", &[("adjust_work", json!({"say": "Anotado.", "work": code("na fila"), "note": "em azul"}))]);
            }
            if ask.contains("pausa") {
                return claude("", &[("pause_work", json!({"say": "Segurei esse.", "work": code("em andamento agora")}))]);
            }
            return begin(if ask.contains("primeiro") { "Primeiro" } else { "Segundo" });
        }
        if ask.contains("Primeiro") {
            return R::Hang(vec![claude_start()]);
        }
        claude(if ask.contains("em azul") { "Fiz o segundo em azul." } else { "Sem o recado." }, &[])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let p = app.call("project_create", json!({"name": "App", "kind": "code"}));
    let c = app.conversation(&p);
    let ask = |text: &str| app.call("send", json!({"conversation_id": c, "text": text, "profile_id": app.profile("code")}))["id"].as_str().unwrap().to_string();
    let work = |front: &str| app.call("conversation_open", json!({"id": c}))["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front).unwrap().clone();
    let a = ask("faz o primeiro");
    app.wait(&c, &a).await;
    let b = ask("faz o segundo");
    app.wait(&c, &b).await;
    assert_eq!((work(&a)["status"].as_str(), work(&b)["status"].as_str()), (Some("running"), Some("queued")));
    // Outra conversa do mesmo projeto cuida da parte dela sem esperar esta.
    let c2 = app.conversation(&p);
    let o = app.call("send", json!({"conversation_id": c2, "text": "faz o segundo", "profile_id": app.profile("code")}))["id"].as_str().unwrap().to_string();
    app.wait(&c2, &o).await;
    let w2 = app.call("conversation_open", json!({"id": c2}))["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == o.as_str()).unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(app.wait(&c2, &w2).await["status"], "done");
    assert_eq!((work(&a)["status"].as_str(), work(&b)["status"].as_str()), (Some("running"), Some("queued")), "a outra conversa não mexe nesta fila");
    let t = ask("acrescenta: em azul");
    app.wait(&c, &t).await;
    assert_eq!(work(&b)["status"], "queued");
    let t = ask("pausa o que está rodando");
    app.wait(&c, &t).await;
    assert_eq!(app.wait(&c, work(&a)["id"].as_str().unwrap()).await["status"], "stopped");
    for _ in 0..200 {
        if work(&b)["status"] == "done" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(work(&b)["status"], "done");
    assert_eq!(app.reply(work(&b)["id"].as_str().unwrap()), "Fiz o segundo em azul.");
}

/// Uma pasta solta aparece na lista, mas só vira projeto quando a pessoa vincula.
#[tokio::test]
async fn workspace_so_entra_quando_ele_vincula() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let extra = dir.path().join("projetos/Antigo");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(extra.join("a.md"), "oi").unwrap();
    let app = { drop(app); open(dir.path()) };
    assert_eq!(app.call("boot", json!({}))["projects"], json!([]));
    let w = app.call("workspaces", json!({}));
    assert_eq!(w["loose"][0]["name"], "Antigo");
    let p = app.call("project_create", json!({"name": "Antigo", "folder": w["loose"][0]["path"]}));
    assert_eq!(app.call("project_open", json!({"id": p["id"]}))["files"][0]["path"], "a.md");
    assert_eq!(app.call("workspaces", json!({}))["loose"], json!([]));
}

/// Memória: a geral atravessa, a do Code fica no Code, workspace fechado não sai, e o Chat manda prompt.
#[tokio::test(flavor = "multi_thread")]
async fn memoria_atravessa_as_conversas() {
    let (url, bodies) = server(|_, body| {
        let last = last_user(body);
        let ask = last.split("</contexto_do_app>").last().unwrap().to_string();
        if last.contains("tool_result") {
            return claude("Certo.", &[]);
        }
        if ask.contains("guarda") {
            return claude("", &[("remember", json!({"add": ["Prefere ser chamado de Capitão"]})), ("update_memory", json!({"status": "status-secreto"}))]);
        }
        if ask.contains("procura") {
            return claude("", &[("search_memory", json!({"query": "tapioca"})), ("look_workspace", json!({"workspace": "Cofre"}))]);
        }
        if ask.contains("vira workspace") {
            return claude("", &[("make_workspace", json!({"say": "Virou!", "name": "Farol", "instructions": "Um app de marés."})), ("update_memory", json!({"status": "ideia guardada"}))]);
        }
        if ask.contains("manda") {
            return claude("", &[("send_to_code", json!({"say": "Mandei pro Code.", "workspace": "aberto", "code": true, "prompt": "Crie o login."}))]);
        }
        claude("Oi!", &[])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let (aberto, cofre) = (app.call("project_create", json!({"name": "Aberto"})), app.call("project_create", json!({"name": "Cofre", "closed": true})));
    let say = |c: String, text: &'static str| {
        let app = &app;
        async move {
            let t = app.call("send", json!({"conversation_id": c, "text": text, "profile_id": app.profile("chat")}))["id"].as_str().unwrap().to_string();
            app.wait(&c, &t).await;
            app.call("conversation_open", json!({"id": c}))["actions"].clone()
        }
    };
    let general = || app.call("general_memory", json!({})).as_array().unwrap().len();
    // Fechado e Code não alimentam a memória geral.
    let a = say(app.conversation(&cofre), "guarda isso: tapioca").await;
    assert_eq!((a[0]["ok"].as_bool(), a[1]["ok"].as_bool(), general()), (Some(false), Some(true), 0), "{a}");
    // O que é do Code fica guardado lá, e o projeto vai e volta sem perder nada.
    let passa = |kind: &str| app.call("project_move", json!({"id": aberto["id"], "kind": kind}))["kind"].clone();
    assert_eq!(passa("code"), "code");
    say(app.conversation(&aberto), "guarda isso").await;
    assert_eq!(passa("projeto"), "projeto");
    assert_eq!(general(), 0);
    let d = app.call("project_open", json!({"id": aberto["id"]}));
    assert_eq!((d["memory"]["status"].as_str(), d["code_memory"]["status"].as_str()), (Some(""), Some("status-secreto")));
    assert!(dir.path().join("projetos/Aberto/Memória do Code.md").exists());
    // Conversa solta: lembra do que foi dito em outra e não alcança o que é fechado.
    let chat = || app.call("chat_create", json!({"title": "papo"}))["conversation"]["id"].as_str().unwrap().to_string();
    say(app.conversation(&aberto), "comi tapioca hoje").await;
    say(chat(), "guarda isso").await;
    assert_eq!(general(), 1);
    let a = say(chat(), "procura a comida").await;
    assert_eq!((a[0]["detail"].as_str(), a[1]["ok"].as_bool()), (Some("1 achados"), Some(false)), "{a}");
    {
        let b = bodies.lock().unwrap();
        let ctx = b.iter().rev().map(last_user).find(|l| l.contains("procura a comida")).unwrap();
        assert!(ctx.contains("Capitão") && ctx.contains("memória fechada"));
        // O único status à vista é o da outra conversa solta, não o do Code nem o do Cofre.
        assert_eq!(ctx.matches("status-secreto").count(), 1);
    }
    // Pelo nome ele abre o fechado, e aí a conversa também se fecha.
    let c = chat();
    let a = say(c.clone(), "procura no Cofre").await;
    assert_eq!(a[1]["ok"], true, "{a}");
    let a = say(c, "guarda isso").await;
    assert_eq!((a.as_array().unwrap().iter().filter(|x| x["tool"] == "remember" && x["ok"] == true).count(), general()), (0, 1), "{a}");
    // A ideia vira workspace por conversa.
    let c = chat();
    let a = say(c.clone(), "isso vira workspace").await;
    assert_eq!((a[0]["ok"].as_bool(), a[1]["ok"].as_bool()), (Some(true), Some(true)), "{a}");
    let boot = app.call("boot", json!({}));
    let farol = boot["projects"].as_array().unwrap().iter().find(|p| p["name"] == "Farol").unwrap();
    assert_eq!((farol["kind"].as_str(), farol["instructions"].as_str()), (Some("projeto"), Some("Um app de marés.")));
    // Abrir o projeto espera a pasta ficar em dia: a tarefa termina um instante antes disso.
    app.call("project_open", json!({"id": farol["id"]}));
    assert!(dir.path().join("projetos/Farol/Memória do projeto.md").exists());
    let a = say(chat(), "manda pro code").await;
    assert_eq!(a[0]["ok"], true, "{a}");
    let d = app.call("project_open", json!({"id": aberto["id"]}));
    let kind = |id: &Value| app.call("boot", json!({}))["projects"].as_array().unwrap().iter().find(|p| p["id"] == *id).unwrap()["kind"].clone();
    assert_eq!((kind(&aberto["id"]), kind(&farol["id"])), (json!("code"), json!("projeto")), "só muda de área o que ele mandou para o Code");
    assert!(d["tasks"].as_array().unwrap().iter().any(|t| t["area"] == "code" && t["request"] == "Crie o login."));
    // Reinstalar: a memória geral e o cadeado voltam da pasta.
    app.call("project_open", json!({"id": cofre["id"]}));
    let app = open_db(dir.path(), "novo.db");
    assert_eq!(app.call("general_memory", json!({}))[0]["text"], "Prefere ser chamado de Capitão");
    let boot = app.call("boot", json!({}));
    assert!(boot["projects"].as_array().unwrap().iter().any(|p| p["name"] == "Cofre" && p["closed"] == true));
    let d = app.call("project_open", json!({"id": aberto["id"]}));
    assert_eq!(d["code_memory"]["status"], "status-secreto");
}

/// Anexo: ela vê a imagem na conversa e no trabalho, lê o texto e leva a imagem para o app.
#[tokio::test(flavor = "multi_thread")]
async fn anexo_chega_ao_modelo_e_vai_para_o_app() {
    let (url, bodies) = server(|_, body| {
        let last = last_user(body);
        if last.contains("tool_result") {
            return if last.contains("logo abaixo") {
                claude("", &[("copy_file", json!({"from": "Anexos/foto.png", "to": "app/foto.png"})), ("update_memory", json!({"status": "ok"}))])
            } else {
                claude("Pronto.", &[])
            };
        }
        if is_front(body) {
            return claude("", &[("start_work", json!({"say": "Vou usar essa foto.", "title": "Pôr a foto", "brief": "use a foto"}))]);
        }
        claude("", &[("read_file", json!({"path": "Anexos/foto.png"}))])
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let p = app.call("project_create", json!({"name": "Fotos"}));
    let c = app.conversation(&p);
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let b64 = |t: &str| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, t);
    let foto = app.call("attach", json!({"project_id": p["id"], "name": "foto.png", "base64": png}));
    let nota = app.call("attach", json!({"project_id": p["id"], "name": "nota.txt", "base64": b64("a cor é turquesa")}));
    assert_eq!((foto.as_str(), nota.as_str()), (Some("Anexos/foto.png"), Some("Anexos/nota.txt")));
    let front = app.call("send", json!({"conversation_id": c, "text": "", "files": [foto, nota], "profile_id": app.profile("chat")}))["id"].as_str().unwrap().to_string();
    assert_eq!(app.wait(&c, &front).await["status"], "done");
    let d = app.call("conversation_open", json!({"id": c}));
    let w = d["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).unwrap()["id"].as_str().unwrap().to_string();
    let end = app.wait(&c, &w).await;
    assert_eq!(end["status"], "done", "{end}");
    assert_eq!(d["messages"][0]["text"], "[Anexo: Anexos/foto.png]\n[Anexo: Anexos/nota.txt]");
    let saved = std::fs::read(dir.path().join("projetos/Fotos/app/foto.png")).unwrap();
    assert_eq!(saved, base64::Engine::decode(&base64::engine::general_purpose::STANDARD, png).unwrap());
    let b = bodies.lock().unwrap();
    let images = |v: &Value| v.to_string().matches("\"media_type\":\"image/png\"").count();
    assert_eq!((images(&b[0]), b[0].to_string().contains("turquesa")), (1, true));
    // O trabalho recebe a foto pela conversa e de novo ao pedir para abrir o arquivo.
    let work: Vec<_> = b.iter().filter(|x| !is_front(x)).collect();
    assert!(!b.iter().any(|x| x.to_string().contains("não abriu")));
    assert_eq!((images(work[0]), images(work[1])), (1, 2));
    assert!(work[1]["messages"].as_array().unwrap().last().unwrap().to_string().contains("\"type\":\"image\""));
    // O zip limpo leva a cópia do app, não a pasta de anexos.
    let z = app.call("project_export", json!({"id": p["id"], "clean": true}));
    let z = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, z.as_str().unwrap()).unwrap();
    let z = zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap();
    assert_eq!(z.file_names().collect::<Vec<_>>(), ["app/foto.png"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn anexo_no_protocolo_compativel() {
    let (url, bodies) = server(|_, _| R::Sse(vec![json!({"choices": [{"delta": {"content": "É vermelho."}, "finish_reason": "stop"}]})])).await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup_openai(&url);
    let p = app.call("project_create", json!({"name": "Fotos"}));
    let c = app.conversation(&p);
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let foto = app.call("attach", json!({"project_id": p["id"], "name": "foto.png", "base64": png}));
    let t = app.call("send", json!({"conversation_id": c, "text": "que cor é essa?", "files": [foto], "profile_id": app.profile("chat")}))["id"].as_str().unwrap().to_string();
    assert_eq!(app.wait(&c, &t).await["status"], "done");
    let b = bodies.lock().unwrap();
    let last = b[0]["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["content"][1]["image_url"]["url"], format!("data:image/png;base64,{png}"));
    assert!(last["content"][2]["text"].as_str().unwrap().contains("que cor é essa?"));
}

/// Servidor de voz: guarda cada pedido inteiro e responde o que `script` mandar.
async fn voice_server(script: impl Fn(&str) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let got = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let (mut buf, mut tmp) = (vec![], [0u8; 65536]);
            loop {
                let n = s.read(&mut tmp).await.unwrap();
                buf.extend_from_slice(&tmp[..n]);
                let Some(h) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&buf[..h]).to_lowercase();
                let len: usize = head.split("content-length: ").nth(1).map_or(0, |v| v.lines().next().unwrap().trim().parse().unwrap());
                if n == 0 || buf.len() >= h + 4 + len {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&buf).to_string();
            let (code, mime, body) = script(&req);
            got.lock().unwrap().push(req);
            let head = format!("HTTP/1.1 {code} X\r\ncontent-type: {mime}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n", body.len());
            s.write_all(head.as_bytes()).await.unwrap();
            s.write_all(&body).await.unwrap();
        }
    });
    (url, seen)
}

#[tokio::test(flavor = "multi_thread")]
async fn voz_ouve_e_fala() {
    use lumna_core::voice::Voice;
    // Este serviço não faz WAV: a fala é pedida de novo no formato dele.
    let (url, seen) = voice_server(|r| match r {
        r if r.starts_with("POST /audio/transcriptions") => (200, "application/json", "{\"text\": \" oi, Emma \"}".into()),
        r if r.contains("\"response_format\"") => (400, "application/json", b"{\"error\": \"formato\"}".to_vec()),
        _ => (200, "audio/mpeg", b"som".to_vec()),
    })
    .await;
    let v = Voice { kind: "openai".into(), base_url: url, key: "segredo".into(), hear: "whisper-x".into(), speak: "fala".into(), voice: "ana".into() };
    assert_eq!(v.hear(b"RIFFsom".to_vec()).await.unwrap(), "oi, Emma");
    let (mime, som) = v.speak("Oi!").await.unwrap();
    assert_eq!((mime.as_str(), som.as_slice()), ("audio/mpeg", b"som".as_slice()));
    assert!(v.speak(" ").await.is_err());
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert!(seen[0].contains("RIFFsom") && seen[0].contains("whisper-x") && seen[0].contains("name=\"language\"") && seen[0].contains("Bearer segredo"));
    assert!(seen[2].contains("\"voice\":\"ana\"") && !seen[2].contains("response_format"));
}

#[tokio::test(flavor = "multi_thread")]
async fn voz_escolhe_o_servico_sozinha() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let voice = || app.call("boot", json!({}))["voice"].clone();
    assert_eq!(voice()["can_hear"], false);
    assert!(dispatch(&app.e, "speak", &json!({"text": "oi"})).unwrap_err().0.contains("Falta um serviço de voz"));
    // Um provedor sem voz conhecida não serve de escolha automática; um sem chave também não.
    app.call("provider_save", json!({"provider": {"id": "", "name": "Outro", "kind": "openai", "base_url": "https://exemplo.com/v1"}, "key": "k"}));
    app.call("provider_save", json!({"provider": {"id": "", "name": "Gemini", "kind": "openai", "base_url": "https://generativelanguage.googleapis.com/v1beta/openai"}, "key": ""}));
    assert_eq!(voice()["can_speak"], false);
    let p = app.call("provider_save", json!({"provider": {"id": "", "name": "Venice", "kind": "openai", "base_url": "https://api.venice.ai/api/v1"}, "key": "k"}));
    assert_eq!(voice()["using"]["name"], "Venice");
    assert_eq!(voice()["now"]["voice"], "pf_dora");
    app.call("voice_save", json!({"provider_id": p["id"], "voice": "pm_alex"}));
    assert_eq!((voice()["now"]["voice"].clone(), voice()["now"]["speak"].clone()), (json!("pm_alex"), json!("tts-kokoro")));
}

#[tokio::test(flavor = "multi_thread")]
async fn voz_propria_no_fish_audio() {
    let (url, seen) = voice_server(|r| match r {
        r if r.starts_with("GET /model") => (200, "application/json", br#"{"items": [{"_id": "abc", "title": "Emma", "type": "tts", "state": "trained"}, {"_id": "x", "title": "Canto", "type": "svc"}]}"#.to_vec()),
        r if r.starts_with("POST /v1/asr") => (200, "application/json", br#"{"text": "<|speaker:0|>oi, Emma"}"#.to_vec()),
        _ => (200, "audio/wav", b"som".to_vec()),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let p = app.call("provider_save", json!({"provider": {"id": "", "name": "Fish Audio", "kind": "fish", "base_url": url}, "key": "segredo"}));
    let e = app.e.clone();
    let call = move |cmd: &'static str, a: Value| {
        let e = e.clone();
        tokio::task::spawn_blocking(move || dispatch(&e, cmd, &a))
    };
    assert_eq!(call("voice_list", json!({"provider_id": p["id"]})).await.unwrap().unwrap(), json!([{"id": "abc", "name": "Emma"}]));
    // Sem voz escolhida não fala, para não sair uma diferente a cada frase.
    app.call("voice_save", json!({"provider_id": p["id"]}));
    assert!(call("speak", json!({"text": "Oi!"})).await.unwrap().unwrap_err().0.contains("Falta escolher a voz"));
    app.call("voice_save", json!({"provider_id": p["id"], "voice": "abc"}));
    assert_eq!(call("speak", json!({"text": "Oi!"})).await.unwrap().unwrap()["base64"], "c29t");
    assert_eq!(call("hear", json!({"base64": "UklGRg=="})).await.unwrap().unwrap(), "oi, Emma");
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("model: s3-pro") && seen[1].contains("\"reference_id\":\"abc\"") && seen[1].contains("Bearer segredo"));
    assert!(seen[2].contains("model: transcribe-2-pro") && seen[2].contains("name=\"audio\""));
    // Falar com um e ouvir com outro.
    let g = app.call("provider_save", json!({"provider": {"id": "", "name": "Gemini", "kind": "openai", "base_url": "https://generativelanguage.googleapis.com/v1beta/openai"}, "key": "k"}));
    app.call("voice_save", json!({"provider_id": p["id"], "voice": "abc", "hear_id": g["id"]}));
    let v = app.call("boot", json!({}))["voice"].clone();
    assert_eq!((v["using"]["name"].clone(), v["listening"]["name"].clone(), v["now"]["hear"].clone()), (json!("Fish Audio"), json!("Gemini"), json!("gemini-3.8-flash")));
}

#[tokio::test(flavor = "multi_thread")]
async fn voz_propria_no_elevenlabs() {
    let (url, seen) = voice_server(|r| match r {
        r if r.starts_with("GET /v2/voices") => (200, "application/json", br#"{"voices": [{"voice_id": "abc", "name": "Emma", "category": "generated"}]}"#.to_vec()),
        r if r.starts_with("POST /v1/speech-to-text") => (200, "application/json", br#"{"text": "oi, Emma"}"#.to_vec()),
        r if r.contains("text-to-speech/abc") => (200, "audio/wav", b"som".to_vec()),
        _ => (402, "application/json", br#"{"detail": {"status": "x", "message": "Plano sem API"}}"#.to_vec()),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let p = app.call("provider_save", json!({"provider": {"id": "", "name": "ElevenLabs", "kind": "elevenlabs", "base_url": url}, "key": "segredo"}));
    let e = app.e.clone();
    let call = move |cmd: &'static str, a: Value| {
        let e = e.clone();
        tokio::task::spawn_blocking(move || dispatch(&e, cmd, &a))
    };
    assert_eq!(call("voice_list", json!({"provider_id": p["id"]})).await.unwrap().unwrap(), json!([{"id": "abc", "name": "Emma"}]));
    app.call("voice_save", json!({"provider_id": p["id"], "voice": "abc"}));
    assert_eq!(call("speak", json!({"text": "Oi!"})).await.unwrap().unwrap()["base64"], "c29t");
    assert_eq!(call("hear", json!({"base64": "UklGRg=="})).await.unwrap().unwrap(), "oi, Emma");
    {
        let seen = seen.lock().unwrap();
        assert!(seen.iter().all(|r| r.contains("xi-api-key: segredo") && !r.contains("Bearer")));
        assert!(seen[1].contains("output_format=wav_24000") && seen[1].contains("\"model_id\":\"eleven_v4\""));
        assert!(seen[2].contains("scribe_v3") && seen[2].contains("name=\"file\""));
    }
    app.call("voice_save", json!({"provider_id": p["id"], "voice": "outra"}));
    assert!(call("speak", json!({"text": "Oi!"})).await.unwrap().unwrap_err().0.contains("Plano sem API"));
    app.call("voice_save", json!({"provider_id": p["id"], "voice": "../x"}));
    assert!(call("speak", json!({"text": "Oi!"})).await.unwrap().is_err());
}

#[tokio::test]
async fn personalidade_separada_e_configuracao_por_xml() {
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    let boot = || app.call("boot", json!({}));
    let model = boot()["emma"]["model_id"].clone();
    assert!(boot()["emma"]["personality"].as_str().unwrap().contains("Emma") && model != "");
    // Sair e voltar pelo arquivo não muda nada, e nenhuma chave sai.
    let p0 = boot()["providers"][0].clone();
    app.call("provider_save", json!({"provider": p0, "key": "sk-ant-segredo-0123456789"}));
    app.call("emma_save", json!({"personality": "Fale \"assim\" & <assado>.\nSempre.", "model_id": model, "effort": "medium"}));
    let v = app.call("provider_save", json!({"provider": {"id": "", "name": "Estúdio", "kind": "elevenlabs", "base_url": "https://api.elevenlabs.io"}, "key": "chave-da-voz-0123456789"}));
    app.call("voice_save", json!({"provider_id": v["id"], "voice": "abc123"}));
    let before = boot();
    let file = app.call("emma_export", json!({}));
    let file = file.as_str().unwrap();
    assert!(!file.contains("segredo") && !file.contains("chave-da-voz"), "{file}");
    let got = app.call("emma_import", json!({"text": file}));
    assert_eq!(got["missing"], json!([]), "{got}");
    for k in ["emma", "profiles", "voice", "models", "providers", "task_limit_usd", "idle_secs"] {
        assert_eq!(boot()[k], before[k], "{k}");
    }
    // Num aparelho novo, com as chaves preenchidas, tudo volta de uma vez.
    let other = tempfile::tempdir().unwrap();
    let novo = open(other.path());
    let got = novo.call("emma_import", json!({"text": file}));
    assert_eq!(got["missing"], json!(["a chave de Anthropic", "a chave de Estúdio", "o serviço de voz Estúdio"]));
    let got = novo.call("emma_import", json!({"text": file.replace("COLE_SUA_CHAVE_AQUI", "sk-nova-0123456789")}));
    assert_eq!(got["missing"], json!([]), "{got}");
    let b = novo.call("boot", json!({}));
    assert_eq!((&b["emma"]["personality"], &b["voice"]["voice"], &b["voice"]["using"]["name"]), (&before["emma"]["personality"], &json!("abc123"), &json!("Estúdio")));
    assert_eq!(b["models"].as_array().unwrap().len(), before["models"].as_array().unwrap().len());

    // Só o que está no arquivo muda; nome novo cria, nome igual atualiza.
    let part = "<emma><especialidades><especialidade nome=\"história\" esforco=\"médio\">Terror.</especialidade><especialidade nome=\"Nutrição\" modelo=\"nao-existe\">Cardápios.</especialidade></especialidades></emma>";
    let got = app.call("emma_import", json!({"text": part}));
    assert_eq!(got["missing"], json!(["o modelo nao-existe"]));
    let list = boot()["profiles"].as_array().unwrap().clone();
    assert_eq!(list.len(), 4);
    let of = |n: &str| list.iter().find(|p| p["name"] == n).unwrap().clone();
    assert_eq!((&of("História")["persona"], &of("História")["effort"], &of("Nutrição")["persona"]), (&json!("Terror."), &json!("medium"), &json!("Cardápios.")));
    assert_eq!(boot()["emma"], before["emma"]);
    // Arquivo com erro não muda nada.
    let bad = "<emma><personalidade>Outra</personalidade><limites gasto=\"0\"/></emma>";
    assert!(dispatch(&app.e, "emma_import", &json!({"text": bad})).is_err());
    assert_eq!(boot()["emma"], before["emma"]);

    // Remover não prende as conversas que usavam a especialidade, e a última não sai.
    let c = app.call("conversation_create", json!({"project_id": app.call("project_create", json!({"name": "P"}))["id"], "profile_id": of("Nutrição")["id"]}));
    for p in &list {
        let left = boot()["profiles"].as_array().unwrap().len();
        assert_eq!(dispatch(&app.e, "delete", &json!({"table": "profiles", "id": p["id"]})).is_ok(), left > 1);
    }
    assert_eq!(app.e.db.profile(c["profile_id"].as_str().unwrap()).unwrap().name, "Nutrição");
}

#[tokio::test]
async fn banco_antigo_junta_as_tres_personalidades() {
    let dir = tempfile::tempdir().unwrap();
    let path = {
        let app = open(dir.path());
        let m = app.call("boot", json!({}))["emma"]["model_id"].clone();
        for (mut p, extra) in app.call("boot", json!({}))["profiles"].as_array().unwrap().clone().into_iter().zip(["Aqui conversa.", "Aqui escreve.", "Aqui programa."]) {
            p["persona"] = json!(format!("Você é a minha Emma, dengosa e esperta. {extra}"));
            p["model_id"] = m.clone();
            app.call("profile_save", json!({"profile": p}));
        }
        dir.path().join("lumna.db")
    };
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("DELETE FROM meta WHERE key IN ('personality','base_model_id','base_effort'); ALTER TABLE tasks DROP COLUMN tools; PRAGMA user_version=4;").unwrap();
    drop(c);
    let app = open(dir.path());
    let b = app.call("boot", json!({}));
    assert_eq!(b["emma"]["personality"], "Você é a minha Emma, dengosa e esperta.");
    assert_eq!(b["profiles"].as_array().unwrap().iter().map(|p| p["persona"].as_str().unwrap()).collect::<Vec<_>>(), ["Aqui conversa.", "Aqui escreve.", "Aqui programa."]);
    assert!(b["emma"]["model_id"] != "" && b["profiles"][0]["model_id"].is_null());
}

fn plugin(id: &str, perms: Value, tools: Value) -> Value {
    json!({"id": id, "name": "Água", "permissions": perms, "tools": tools})
}

/// Gravar não basta: o app abre a tela, e o defeito volta para ela corrigir antes de dizer que está pronto.
#[tokio::test(flavor = "multi_thread")]
async fn plugin_com_defeito_volta_para_correcao() {
    let (url, bodies) = server(|n, _| match n {
        0 => claude("", &[("plugin_create", json!({"manifest": plugin("agua", json!(["storage"]), json!([])), "html": "<main class='screen'>v1</main>"}))]),
        1 => claude("Criei seu plug-in de água, está pronto!", &[]),
        2 => claude("", &[("plugin_update", json!({"id": "agua", "html": "<main class='screen'>v2</main>"}))]),
        _ => claude("Criei seu plug-in de água e testei os botões.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    app.call("plugin_checker", json!({"on": true}));
    let made = app.call("chat_create", json!({"title": "x"}));
    let conv = made["conversation"]["id"].as_str().unwrap().to_string();
    // Faz o papel da tela: a primeira versão dá erro, a segunda passa.
    let (e, log) = (app.e.clone(), app.log.clone());
    tokio::spawn(async move {
        let mut done = 0;
        while done < 2 {
            let asked: Vec<String> = log.0.lock().unwrap().iter().filter_map(|x| match x { Event::PluginCheck { token, .. } => Some(token.clone()), _ => None }).collect();
            if let Some(t) = asked.get(done) {
                let problems = if done == 0 { json!(["somar is not defined"]) } else { json!([]) };
                dispatch(&e, "plugin_checked", &json!({"token": t, "report": {"problems": problems, "dead": [], "buttons": 2}})).unwrap();
                done += 1;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    let t = app.send(&conv, "cria um plug-in de água");
    let end = app.wait(&conv, &t).await;
    assert_eq!((end["status"].as_str(), end["warning"].as_str()), (Some("done"), None), "{end}");
    let b = bodies.lock().unwrap();
    assert!(b[1]["messages"].to_string().contains("somar is not defined"), "o recibo conta o defeito");
    assert!(b[2]["messages"].to_string().contains("deu erro quando o app abriu"), "não aceita dizer pronto com defeito");
    assert_eq!(b.len(), 4, "testou de verdade, então pode dizer que testou");
    assert_eq!(app.reply(&t), "Criei seu plug-in de água e testei os botões.");
}

/// Um plug-in instalado com ferramenta mal descrita ia em todo pedido e a API recusava a conversa inteira.
#[tokio::test(flavor = "multi_thread")]
async fn plugin_quebrado_nao_derruba_a_conversa() {
    let (url, bodies) = server(|n, _| match n {
        0 => claude("", &[("plugin_feed_buscar", json!({}))]),
        _ => claude("Não consegui buscar agora.", &[]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let install = |id: &str, m: Value| {
        let d = dir.path().join("plugins").join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("manifest.json"), m.to_string()).unwrap();
        std::fs::write(d.join("index.html"), "<p>oi</p>").unwrap();
        std::fs::write(d.join("state.json"), r#"{"enabled": true}"#).unwrap();
    };
    let tool = |name: &str, schema: Value, action: Value| json!([{"name": name, "description": "d", "input_schema": schema, "action": action}]);
    install("ruim", plugin("ruim", json!(["storage"]), tool("ler", json!({"type": "string"}), json!({"kind": "storage_get", "key": "a"}))));
    // Endereço que não existe: a busca falha, mas a tarefa segue.
    install("feed", plugin("feed", json!(["http"]), tool("buscar", Value::Null, json!({"kind": "http_get", "url": "https://nao-existe.invalid/feed"}))));
    let made = app.call("chat_create", json!({"title": "x"}));
    let conv = made["conversation"]["id"].as_str().unwrap().to_string();
    let t = app.send(&conv, "o que tem no feed?");
    assert_eq!(app.wait(&conv, &t).await["status"], "done");
    let b = bodies.lock().unwrap();
    let names = b[0]["tools"].to_string();
    assert!(names.contains("plugin_feed_buscar"), "{names}");
    assert!(!names.contains("plugin_ruim_ler"));
    assert!(b[1]["messages"].to_string().contains("Não consegui buscar"));
    app.call("plugin_set_enabled", json!({"id": "ruim", "enabled": false}));
}

/// A personalidade dele vem primeiro, com nome, diz que vale mais do que as regras do app e é lembrada no fim.
#[tokio::test(flavor = "multi_thread")]
async fn personalidade_manda_no_jeito_de_falar() {
    let (url, bodies) = server(|_, _| claude("Oi, meu bem.", &[])).await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let emma = app.call("boot", json!({}))["emma"].clone();
    app.call("emma_save", json!({"personality": "Dengosa e debochada.", "model_id": emma["model_id"], "effort": emma["effort"]}));
    let made = app.call("chat_create", json!({"title": "x"}));
    let conv = made["conversation"]["id"].as_str().unwrap().to_string();
    let t = app.send(&conv, "oi");
    app.wait(&conv, &t).await;
    let s = &bodies.lock().unwrap()[0]["system"];
    let s = s.as_str().or(s[0]["text"].as_str()).unwrap().to_string();
    assert!(s.starts_with("# Quem você é\n\nDengosa e debochada."), "{s}");
    assert!(s.find("siga o que ele escreveu").unwrap() < s.find("# Como você trabalha").unwrap());
    assert!(s.rfind("# Antes de cada resposta").unwrap() > s.rfind("# Esta é a conversa").unwrap());
}

/// A tela de um plug-in conversa com ela de verdade, sempre na mesma conversa, e só com a permissão declarada.
#[tokio::test(flavor = "multi_thread")]
async fn plugin_conversa_com_a_emma() {
    let (url, bodies) = server(|n, _| claude(if n == 0 { "Oi, meu bem." } else { "Lembro sim." }, &[])).await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup(&url);
    let html = "<main class='screen'>x</main>";
    app.call("plugin_create", json!({"manifest": plugin("voz", json!(["voice", "emma"]), json!([])), "html": html}));
    app.call("plugin_create", json!({"manifest": plugin("mudo", json!(["storage"]), json!([])), "html": html}));
    assert!(dispatch(&app.e, "plugin_ask", &json!({"id": "mudo", "text": "oi"})).unwrap_err().0.contains("emma"));
    assert!(dispatch(&app.e, "plugin_voice", &json!({"id": "mudo"})).is_err());
    assert_eq!(app.call("plugin_voice", json!({"id": "voz"})), json!({"hear": false, "speak": false}));
    let mut convs = vec![];
    for (text, reply) in [("oi", "Oi, meu bem."), ("lembra de mim?", "Lembro sim.")] {
        let t = app.call("plugin_ask", json!({"id": "voz", "text": text, "spoken": true, "about": "Papo de bar"}));
        let conv = t["conversation_id"].as_str().unwrap().to_string();
        app.wait(&conv, t["id"].as_str().unwrap()).await;
        assert_eq!(app.reply(t["id"].as_str().unwrap()), reply);
        convs.push(conv);
    }
    assert_eq!(convs[0], convs[1]);
    let b = bodies.lock().unwrap();
    let system = b[0]["system"].to_string();
    assert!(system.contains("É uma conversa falada") && system.contains("Papo de bar") && system.contains("Um chat de voz ao vivo é um plug-in"), "{system}");
    assert!(b[0]["messages"].to_string().contains("Voz: desligada") && b[0]["messages"].to_string().contains("Água (voz)"));
    assert!(b[1]["messages"].to_string().contains("Oi, meu bem."), "a conversa continua");
}
