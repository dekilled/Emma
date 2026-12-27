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
    let log = Log::default();
    let e = Engine::new(
        &dir.join("lumna.db"),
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
            ("save_records", json!({"records": [{"kind": "personagem", "name": "Lívia", "content": "Faroleira, 31 anos."}]})),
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
        let t = app.send(&c, "manda ver no cap 1");
        let t = app.wait(&c, &t).await;
        assert_eq!(t["status"], "done", "{t}");
        assert_eq!(t["warning"], Value::Null);
        let text = std::fs::read_to_string(dir.path().join("projetos/O Farol/capitulos/01.md")).unwrap();
        assert!(text.contains("Lívia já estava acordada"));
        // Duas voltas, cada uma: 100 entrada, 200 escrita em cache, 300 lida do cache, 50 saída.
        let want = 2.0 * (100.0 * 4.0 + 50.0 * 20.0 + 300.0 * 0.2 + 200.0 * 5.0) / 1e6;
        assert!((t["cost_usd"].as_f64().unwrap() - want).abs() < 1e-9, "{t}");
        assert!(app.log.0.lock().unwrap().iter().any(|e| matches!(e, Event::Delta { .. })));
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
    let (a, z) = (b[0]["messages"].as_array().unwrap(), b[1]["messages"].as_array().unwrap());
    let strip = |v: &Value| v.to_string().replace(",\"cache_control\":{\"type\":\"ephemeral\"}", "").replace("\"cache_control\":{\"type\":\"ephemeral\"},", "");
    assert_eq!(strip(&a[0]), strip(&z[0]));
    assert_eq!(b[0]["system"], b[1]["system"]);
    assert_eq!(z[1]["content"][0]["signature"], "assinatura==");
    assert!(b[0]["system"].to_string().contains("Romance no litoral"));
    assert_eq!(b[0]["output_config"]["effort"], "low");
}

#[tokio::test(flavor = "multi_thread")]
async fn nao_aceita_dizer_que_fez_sem_fazer() {
    let (url, bodies) = server(|n, _| match n {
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
    let t = app.send(&c, "faz o cap 1");
    let t = app.wait(&c, &t).await;
    assert_eq!(t["status"], "done");
    assert_eq!(t["warning"], Value::Null);
    assert!(dir.path().join("projetos/P/cap1.md").exists());
    let shown = app.reply(t["id"].as_str().unwrap());
    assert!(!shown.contains("todinho"), "a mentira não pode ficar na tela: {shown}");
    let b = bodies.lock().unwrap();
    assert!(last_user(&b[1]).contains("nenhuma ferramenta gravou nada"));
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
    assert!(t["warning"].as_str().unwrap().contains("não registrou nenhuma gravação"));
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
    let (url, bodies) = server(|n, _| match n {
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
        id = app.send(&c, "faz o a.md");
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
    app.call("settings_save", json!({"task_limit_usd": 0.045, "idle_secs": 30}));
    let p = app.call("project_create", json!({"name": "P"}));
    app.call("file_write", json!({"project_id": p["id"], "path": "grande.md", "content": "a".repeat(20_000)}));
    let c = app.conversation(&p);
    let id = app.send(&c, "olha");
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "paused_budget", "{t}");
    assert_eq!(bodies.lock().unwrap().len(), 1, "a segunda volta nem foi pedida");
    assert!(t["cost_usd"].as_f64().unwrap() <= 0.045);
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
            oa(json!({"role":"assistant","content":"Já vou, "}), Value::Null),
            oa(json!({"content":"coração."}), Value::Null),
            oa(json!({"tool_calls":[{"index":0,"id":"x1","function":{"name":"write_file","arguments":"{\"path\":\"a.md\","}}]}), Value::Null),
            oa(json!({"tool_calls":[{"index":0,"function":{"arguments":"\"content\":\"olá, avó\"}"}}]}), Value::Null),
            oa(json!({"tool_calls":[{"index":1,"id":"x2","function":{"name":"update_memory","arguments":"{\"status\":\"ok\"}"}}]}), Value::Null),
            oa(json!({}), json!("tool_calls")),
            json!({"choices":[],"usage":{"prompt_tokens":1000,"completion_tokens":100,"prompt_tokens_details":{"cached_tokens":400}}}),
        ]),
        1 => R::Drop(vec![oa(json!({"content":"meia resp"}), Value::Null)]),
        _ => R::Sse(vec![oa(json!({"content":"Feito."}), json!("stop"))]),
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let app = open(dir.path());
    app.setup_openai(&url);
    let c = app.conversation(&app.call("project_create", json!({"name": "P"})));
    let id = app.send(&c, "cria a.md");
    let t = app.wait(&c, &id).await;
    assert_eq!(t["status"], "done", "{t}");
    assert_eq!(app.reply(&id), "Já vou, coração.\n\nFeito.", "a meia resposta foi descartada");
    assert_eq!(std::fs::read_to_string(dir.path().join("projetos/P/a.md")).unwrap(), "olá, avó");
    let b = bodies.lock().unwrap();
    assert_eq!(b.len(), 3);
    assert_eq!(b[1]["messages"].as_array().unwrap().last().unwrap()["tool_call_id"], "x2");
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
    let (url, _) = server(|n, _| match n {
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
    let id = app.send(&c, "faz o 2");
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
