//! Provedor simulado falando o protocolo real por HTTP, e o motor aberto numa pasta temporária.
#![allow(dead_code)]

use lumna_core::{api::dispatch, Engine, Event, EventSink, MemorySecrets};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub type Bodies = Arc<Mutex<Vec<Value>>>;

pub enum R {
    Sse(Vec<Value>),
    Status(u16, Value),
    /// Manda o começo e fica em silêncio.
    Hang(Vec<Value>),
    /// Manda o começo e derruba a conexão.
    Drop(Vec<Value>),
}

pub async fn server(script: impl Fn(usize, &Value) -> R + Send + Sync + 'static) -> (String, Bodies) {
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

pub fn is_front(body: &Value) -> bool {
    body["tools"].to_string().contains("start_work")
}
pub fn begin(title: &str) -> R {
    claude("", &[("start_work", json!({"say": "Bora! Já comecei aqui.", "title": title, "brief": "O que ele pediu."}))])
}
/// A conversa só abre o trabalho; o roteiro e os pedidos guardados são do trabalho.
pub async fn worker(script: impl Fn(usize, &Value) -> R + Send + Sync + 'static) -> (String, Bodies) {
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

pub fn claude_start() -> Value {
    json!({"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-6","content":[],
        "stop_reason":null,"stop_sequence":null,"stop_details":null,"container":null,
        "usage":{"input_tokens":100,"output_tokens":1,"cache_creation_input_tokens":200,"cache_read_input_tokens":300,
                 "cache_creation":null,"inference_geo":null,"output_tokens_details":null,"server_tool_use":null,"service_tier":"standard","speed":null}}})
}
/// Monta uma resposta no formato da Anthropic: texto e/ou ferramentas.
pub fn claude(text: &str, tools: &[(&str, Value)]) -> R {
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
pub struct Log(pub Arc<Mutex<Vec<Event>>>);
impl EventSink for Log {
    fn emit(&self, e: Event) {
        self.0.lock().unwrap().push(e);
    }
}

pub struct App {
    pub e: Arc<Engine>,
    pub log: Log,
}

pub fn open(dir: &Path) -> App {
    open_db(dir, "lumna.db")
}

/// Outro banco sobre a mesma pasta de projetos: é o que sobra depois de reinstalar o app.
pub fn open_db(dir: &Path, db: &str) -> App {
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
    pub fn call(&self, cmd: &str, a: Value) -> Value {
        dispatch(&self.e, cmd, &a).unwrap_or_else(|x| panic!("{cmd}: {x}"))
    }
    pub fn setup(&self, url: &str) {
        let p = self.call("boot", json!({}))["providers"][0].clone();
        self.call("provider_save", json!({"provider": {"id": p["id"], "name": "Teste", "kind": "anthropic", "base_url": url}, "key": "sk-teste"}));
    }
    pub fn setup_openai(&self, url: &str) {
        let p = self.call("provider_save", json!({"provider": {"id": "", "name": "Compat", "kind": "openai", "base_url": url}, "key": "k"}));
        let m = self.call("model_save", json!({"model": {"id": "", "provider_id": p["id"], "name": "modelo-x", "price_in": 1.0, "price_out": 2.0,
            "price_cache_read": 0.5, "price_cache_write": 1.0, "max_output": 8000, "reasoning": false}}));
        for mut pr in self.call("boot", json!({}))["profiles"].as_array().unwrap().clone() {
            pr["model_id"] = m["id"].clone();
            self.call("profile_save", json!({"profile": pr}));
        }
    }
    pub fn conversation(&self, project: &Value) -> String {
        self.call("conversation_create", json!({"project_id": project["id"]}))["id"].as_str().unwrap().into()
    }
    pub fn profile(&self, key: &str) -> Value {
        self.call("boot", json!({}))["profiles"].as_array().unwrap().iter().find(|p| p["key"] == key).unwrap()["id"].clone()
    }
    pub fn send(&self, conv: &str, text: &str) -> String {
        self.call("send", json!({"conversation_id": conv, "text": text, "profile_id": self.profile("chat")}))["id"].as_str().unwrap().into()
    }
    pub async fn wait(&self, conv: &str, task: &str) -> Value {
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
    pub async fn send_work(&self, conv: &str, text: &str) -> String {
        let front = self.send(conv, text);
        assert_eq!(self.wait(conv, &front).await["status"], "done");
        let c = self.call("conversation_open", json!({"id": conv}));
        let w = c["tasks"].as_array().unwrap().iter().find(|t| t["parent_id"] == front.as_str()).expect("nenhum trabalho começou").clone();
        w["id"].as_str().unwrap().into()
    }
    pub fn reply(&self, task: &str) -> String {
        self.e.db.reply(task).unwrap().text
    }
}

