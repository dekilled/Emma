// Ponte do plug-in com o Lumna. Roda antes do código dele, dentro da moldura isolada.
(() => {
  const query = new URLSearchParams(location.search);
  const check = query.has("check");
  const can = __PERMISSOES__;
  const post = (m) => parent.postMessage(m, "*");
  const said = (e) => String((e && e.message) || e || "erro sem descrição").slice(0, 300);
  const theme = (vars) => { for (const [k, v] of Object.entries(vars)) document.documentElement.style.setProperty(k, v); };
  try { theme(JSON.parse(query.get("theme") || "{}")); } catch { /* fica com as cores de fábrica */ }

  const problems = [];
  function problem(text) {
    if (problems.includes(text) || problems.length >= 8) return;
    problems.push(text);
    if (!check) post({ lumna: "problem", text });
  }
  addEventListener("error", (e) => { if (e.message) problem(`${e.message}${e.lineno > __LINHAS__ ? ` (linha ${e.lineno - __LINHAS__} do HTML)` : ""}`); });
  addEventListener("unhandledrejection", (e) => problem(said(e.reason)));
  document.addEventListener("securitypolicyviolation", (e) => {
    if (e.violatedDirective === "form-action") return problem("um formulário tentou sair da tela: use event.preventDefault() no submit");
    problem(`o app bloqueou ${e.blockedURI || "um conteúdo de fora"} (${e.effectiveDirective}): plug-in não carrega nada de fora, tudo vai dentro do HTML e a internet é por Lumna.http(url)`);
  });

  // O microfone e a voz do navegador não existem nesta moldura. Como a tela costuma tratar a falha com
  // uma frase bonita, sem isto ela passava por pronta e o botão de falar não fazia nada.
  const own = document.currentScript;
  addEventListener("load", () => {
    const code = [...document.scripts].filter((s) => s !== own).map((s) => s.textContent).join("\n");
    if (/SpeechRecognition|getUserMedia|MediaRecorder|speechSynthesis/.test(code)) {
      problem("a tela usa o microfone ou a voz do navegador, que não funcionam em plug-in: troque por Lumna.voice.listen e Lumna.voice.say (permissão voice) e, para a Emma responder, Lumna.emma.ask (permissão emma)");
    }
  });

  let seq = 0, calls = 0;
  const pending = new Map();
  addEventListener("message", (e) => {
    const d = e.data;
    if (e.source !== parent || !d) return;
    if (d.lumna === "theme") return theme(d.vars);
    const p = pending.get(d.id);
    if (!p) return;
    // Andamento de um pedido que ainda não terminou: volume da voz ou texto chegando.
    if (d.lumna === "event") { try { p.on?.[d.name]?.(d.value); } catch (e) { problem(said(e)); } return; }
    if (d.lumna !== "result") return;
    pending.delete(d.id);
    d.error ? p.reject(new Error(d.error)) : p.resolve(d.value);
  });
  const ask = (method, params, on) => new Promise((resolve, reject) => {
    const id = ++seq;
    pending.set(id, { resolve, reject, on });
    post({ lumna: "call", id, method, params });
  });

  // Na conferência os dados são de mentira: nada do que a pessoa guardou é lido nem mudado.
  const fake = new Map();
  const copy = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
  async function pretend(method, p, on) {
    const need = method.split(".")[0];
    if (need !== "settings" && !can.includes(need)) {
      problem(`a tela usa ${method}, mas o manifesto não declara a permissão ${need}`);
      throw new Error(`Sem a permissão ${need}.`);
    }
    if (method === "storage.get") return fake.has(p.key) ? copy(fake.get(p.key)) : null;
    if (method === "storage.set") { fake.set(p.key, copy(p.value)); return { ok: true, key: p.key }; }
    if (method === "storage.list") return [...fake.keys()];
    if (method === "storage.delete") return { ok: true, key: p.key, existed: fake.delete(p.key) };
    if (method === "notify") return null;
    // Sem microfone, sem som e sem gastar com o modelo.
    if (need === "voice" || need === "emma") {
      if (method === "voice.status") return { hear: true, speak: true };
      await new Promise((ok) => setTimeout(ok, 120));
      if (method === "voice.listen") { on?.level?.(0.4); return "Teste"; }
      if (method === "emma.ask") { on?.text?.("Resposta de teste."); return "Resposta de teste."; }
      return null;
    }
    return ask(method, p);
  }
  const call = (method, params = {}, on) => { calls++; return check ? pretend(method, params, on) : ask(method, params, on); };
  window.Lumna = {
    call,
    storage: {
      get: (key) => call("storage.get", { key }), set: (key, value) => call("storage.set", { key, value }),
      list: () => call("storage.list"), delete: (key) => call("storage.delete", { key }),
    },
    settings: () => call("settings.get"),
    http: (url) => call("http.get", { url }),
    notify: (title, body) => call("notify", { title, body }),
    voice: {
      status: () => call("voice.status"),
      listen: ({ onLevel, silence } = {}) => call("voice.listen", { silence }, { level: onLevel }),
      stop: () => call("voice.stop"),
      say: (text) => call("voice.say", { text: String(text ?? "") }),
      hush: () => call("voice.hush"),
    },
    emma: {
      ask: (text, { speak = false, onText, about = "" } = {}) => call("emma.ask", { text: String(text ?? ""), speak: !!speak, about: String(about) }, { text: onText }),
      stop: () => call("emma.stop"),
    },
  };
  if (!check) return;

  // Conferência: abre, preenche os campos, toca em cada botão e conta o que aconteceu.
  window.alert = () => {}; window.confirm = () => true; window.prompt = () => "Teste";
  const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  const seen = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !el.disabled; };
  const label = (b) => (b.getAttribute("aria-label") || b.innerText || b.value || b.id || "sem nome").trim().replace(/\s+/g, " ").slice(0, 40);
  const SAMPLE = { number: "1", range: "1", date: "2027-01-15", time: "10:30", "datetime-local": "2027-01-15T10:30", month: "2027-01", week: "2027-W02", email: "teste@exemplo.com", url: "https://exemplo.com", tel: "11999999999", color: "#336699" };
  function fill() {
    for (const f of document.querySelectorAll("input,textarea")) {
      if (f.value || !seen(f) || f.readOnly || ["checkbox", "radio", "file", "button", "submit", "reset", "hidden"].includes(f.type)) continue;
      f.value = SAMPLE[f.type] || "Teste";
      f.dispatchEvent(new Event("input", { bubbles: true }));
      f.dispatchEvent(new Event("change", { bubbles: true }));
    }
  }
  const values = () => [...document.querySelectorAll("input,textarea,select")].map((f) => f.value + f.checked).join("|") + document.activeElement?.id;
  addEventListener("load", async () => {
    await wait(900);
    const dead = [], done = new Set();
    let changed = 0;
    new MutationObserver(() => changed++).observe(document.documentElement, { subtree: true, childList: true, attributes: true, characterData: true });
    if (!document.body.innerText.trim() && !document.querySelector("canvas,svg,img,input,button")) problem("a tela abre em branco");
    const draws = !!document.querySelector("canvas,audio,video");
    for (let turn = 0; turn < 12; turn++) {
      const b = [...document.querySelectorAll("button,input[type=submit],input[type=button],[role=button]")].find((x) => seen(x) && !done.has(label(x)));
      if (!b) break;
      done.add(label(b));
      fill();
      await wait(30);
      const before = [changed, calls, values()].join();
      b.click();
      await wait(220);
      // Botão já escolhido, como o filtro que abre marcado, não precisa mudar nada.
      const on = ["aria-pressed", "aria-checked", "aria-selected"].some((a) => b.getAttribute(a) === "true") || /\b(on|active|ativo|selected)\b/.test(b.className);
      if (before === [changed, calls, values()].join() && !draws && !on) dead.push(label(b));
    }
    await wait(200);
    post({ lumna: "checked", problems, dead, buttons: done.size });
  });
})();
