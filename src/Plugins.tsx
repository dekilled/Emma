import { Download, MessageCircle, Mic, Pencil, Plus, Puzzle, Trash2, Upload } from "lucide-react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { RefObject, useCallback, useEffect, useRef, useState } from "react";
import { call, ConversationData, notifyUser, onEvent, Plugin, PluginCheck, Task } from "./api";
import { hush, listen, say, speaker, unlisten } from "./voice";
import { Confirm } from "./ui";

export function usePlugins(onError: (e: unknown) => void) {
  const [plugins, setPlugins] = useState<Plugin[]>();
  const reload = useCallback(() => call<Plugin[]>("plugins_list").then(setPlugins, onError), [onError]);
  useEffect(() => { reload(); }, [reload]);
  return { plugins, reload };
}

const PERM: Record<string, string> = { storage: "guardar dados próprios", http: "acessar a internet", notify: "mandar notificação", voice: "usar o microfone e a voz", emma: "conversar com a Emma por você" };
export const permText = (p: Plugin) =>
  p.manifest.permissions.length ? p.manifest.permissions.map((x) => PERM[x] ?? x).join(", ") : "nenhuma permissão";

const THEME_VARS = ["--bg", "--raise", "--line", "--text", "--dim", "--accent", "--moon", "--on-moon", "--hers", "--bad", "--good", "--font"];

const themeVars = () => {
  const root = getComputedStyle(document.documentElement);
  const vars: Record<string, string> = Object.fromEntries(THEME_VARS.map((v) => [v, root.getPropertyValue(v).trim()]));
  vars["color-scheme"] = document.documentElement.dataset.theme === "light" ? "light" : "dark";
  return vars;
};
/** A tela vem de um endereço próprio, isolada do app, com o tema junto. */
const address = (id: string, check = false) =>
  `${convertFileSrc(id, "plugin")}?theme=${encodeURIComponent(JSON.stringify(themeVars()))}${check ? "&check" : ""}`;

type FromPlugin = { lumna?: string; id?: number; method?: string; params?: object; text?: string } & Partial<PluginCheck>;

type Params = { text?: string; speak?: boolean; about?: string; silence?: number };
type Tell = (name: "level" | "text", value: unknown) => void;
/** Voz e conversa com a Emma, que passam pela tela do app. `mic` conta quando o microfone abre e fecha. */
function live(id: string, mic: (on: boolean) => void) {
  let task: string | undefined, gone = false;
  const can = async (what: "hear" | "speak") => {
    const v = await call<{ hear: boolean; speak: boolean }>("plugin_voice", { id });
    if (!v[what]) throw what === "hear" ? "Falta um serviço que ouça. Escolha em Configurações, Voz." : "Falta escolher a voz da Emma em Configurações, Voz.";
    if (gone) throw "A tela foi fechada.";
  };
  async function ask({ text = "", speak = false, about = "" }: Params, tell: Tell) {
    if (speak) await can("speak");
    const voice = speak ? speaker(`plugin:${id}`) : undefined;
    const seen = new Map<string, string>();
    let mine = "", done: (t: Task) => void = () => {};
    const end = new Promise<Task>((ok) => { done = ok; });
    const ended = new Map<string, Task>();
    const show = (t: string) => { if (gone) return; tell("text", t); voice?.text(t); };
    const off = await onEvent((e) => {
      if (e.type === "delta" || e.type === "replace") {
        const all = e.type === "delta" ? (seen.get(e.task_id) ?? "") + e.text : e.text;
        seen.set(e.task_id, all);
        if (e.task_id === mine) show(all);
      } else if (e.type === "task" && e.task.status !== "running" && e.task.status !== "queued") {
        ended.set(e.task.id, e.task);
        if (e.task.id === mine) done(e.task);
      }
    });
    try {
      // O primeiro evento pode chegar antes desta resposta; por isso tudo é anotado desde já.
      const t = await call<Task>("plugin_ask", { id, text, about, spoken: speak });
      mine = task = t.id;
      if (seen.get(mine)) show(seen.get(mine)!);
      const last = ended.get(mine) ?? (await end);
      if (last.status === "stopped") { voice && hush(); return seen.get(mine) ?? ""; }
      if (last.status !== "done") throw last.error || "A Emma não conseguiu responder.";
      const talk = await call<ConversationData>("conversation_open", { id: t.conversation_id });
      const reply = talk.messages.find((m) => m.role === "assistant" && m.task_id === mine)?.text ?? "";
      if (!gone) { tell("text", reply); await voice?.end(reply); }
      return reply;
    } catch (e) {
      if (voice) hush();
      throw e;
    } finally {
      off();
      if (task === mine) task = undefined;
    }
  }
  const run: Record<string, (p: Params, tell: Tell) => unknown> = {
    "voice.status": () => call("plugin_voice", { id }),
    "voice.listen": async (p, tell) => {
      await can("hear");
      mic(true);
      try {
        return await listen((v) => tell("level", v), Math.min(5, Math.max(0.6, Number(p.silence) || 1.2)));
      } finally { mic(false); }
    },
    "voice.stop": () => unlisten(true),
    "voice.say": async (p) => { await can("speak"); await say(`plugin:${id}`, p.text ?? ""); },
    "voice.hush": () => { unlisten(); hush(); },
    "emma.ask": ask,
    "emma.stop": async () => { hush(); if (task) await call("task_stop", { id: task }); },
  };
  return { run, close: () => { gone = true; unlisten(); hush(); } };
}

/** Liga a moldura do plug-in ao app. A permissão é conferida do outro lado, no Rust. */
function useBridge(id: string, frame: RefObject<HTMLIFrameElement | null>, on: (d: FromPlugin) => void, mic: (on: boolean) => void = () => {}) {
  const heard = useRef(on);
  heard.current = on;
  useEffect(() => {
    const app = live(id, mic);
    const onMessage = async (e: MessageEvent) => {
      if (!frame.current || e.source !== frame.current.contentWindow) return;
      const d = e.data as FromPlugin;
      if (d?.lumna !== "call" || !d.method) return void (d?.lumna && heard.current(d));
      const reply = (value: unknown, error?: string) =>
        frame.current?.contentWindow?.postMessage({ lumna: "result", id: d.id, value, error }, "*");
      try {
        const own = Object.hasOwn(app.run, d.method) && app.run[d.method];
        if (own) {
          const tell: Tell = (name, value) => frame.current?.contentWindow?.postMessage({ lumna: "event", id: d.id, name, value }, "*");
          return reply((await own((d.params ?? {}) as Params, tell)) ?? null);
        }
        const value = await call<unknown>("plugin_bridge", { id, method: d.method, params: d.params ?? {} });
        const note = (value as { notify?: { title: string; body: string } })?.notify;
        if (note) notifyUser(note.title, note.body);
        reply(value);
      } catch (err) {
        reply(null, String(err));
      }
    };
    addEventListener("message", onMessage);
    return () => { removeEventListener("message", onMessage); app.close(); };
  }, [id, frame]);
}

export function PluginScreen({ plugin, onFix }: { plugin: Plugin; onFix: (text: string) => void }) {
  const { id, name } = plugin.manifest;
  const frame = useRef<HTMLIFrameElement>(null);
  const [src] = useState(() => address(id));
  const [problems, setProblems] = useState<string[]>([]);
  const [mic, setMic] = useState(false);
  useBridge(id, frame, (d) => {
    const text = d.text;
    if (d.lumna === "problem" && text) setProblems((p) => (p.includes(text) || p.length >= 5 ? p : [...p, text]));
  }, setMic);
  return (
    <div className="plugin-stage">
      <iframe ref={frame} className="plugin-frame" title={name} sandbox="allow-scripts allow-forms allow-modals" src={src} />
      {/* Quem avisa que o microfone abriu é o app, não o plug-in. */}
      {mic && <button className="mic-on" aria-label="Microfone aberto. Fechar" title="Microfone aberto. Toque para fechar" onClick={() => unlisten()}><Mic /></button>}
      {problems.length > 0 && (
        <div className="preview-errors" role="alert">
          <ul>{problems.map((p) => <li key={p}>{p}</li>)}</ul>
          <div className="buttons">
            <button onClick={() => setProblems([])}>Dispensar</button>
            <button className="primary" onClick={() => onFix(`Abri o plug-in ${name} (${id}) e ele deu erro. Corrige, por favor:\n${problems.map((p) => "- " + p).join("\n")}`)}>Pedir para a Emma corrigir</button>
          </div>
        </div>
      )}
    </div>
  );
}

function OneCheck({ id, onDone }: { id: string; onDone: (c: PluginCheck) => void }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [src] = useState(() => address(id, true));
  useBridge(id, frame, (d) => { if (d.lumna === "checked") onDone({ problems: d.problems ?? [], dead: d.dead ?? [], buttons: d.buttons ?? 0 }); });
  useEffect(() => {
    // Com o app escondido o navegador segura os relógios da moldura; aí o silêncio não prova defeito.
    const t = setTimeout(() => { if (document.visibilityState === "visible") onDone({ problems: ["a tela travou ou saiu da página durante o teste"], dead: [], buttons: 0 }); }, 14_000);
    return () => clearTimeout(t);
  }, []);
  return <iframe ref={frame} className="plugin-check" title="Teste do plug-in" aria-hidden tabIndex={-1} sandbox="allow-scripts allow-forms" src={src} />;
}

/** O app web que a Emma acabou de fazer, aberto escondido. `undefined` é "não deu para testar", que não é defeito. */
function AppCheck({ name, onDone }: { name: string; onDone: (c?: PluginCheck) => void }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [src] = useState(() => convertFileSrc(name, "teste"));
  useEffect(() => {
    const problems: string[] = [];
    let opened = 0;
    const done = (buttons: number) => onDone({ problems, dead: [], buttons });
    const on = (e: MessageEvent) => {
      const m = e.source === frame.current?.contentWindow ? e.data?.lumna : undefined;
      if (!m) return;
      // Sem internet, a biblioteca de fora não abre: isso não é defeito do app.
      if (typeof m.error === "string" && !/^Não carregou: https?:\/\/(?!teste\.)/.test(m.error) && !problems.includes(m.error) && problems.length < 5) problems.push(m.error);
      // Um botão de recomeçar recarrega a página, e o teste já viu o que precisava.
      if (m.started && ++opened > 1) done(1);
      if (typeof m.checked === "number") done(m.checked);
    };
    addEventListener("message", on);
    const t = setTimeout(() => (problems.length ? done(0) : onDone()), 14_000);
    return () => { removeEventListener("message", on); clearTimeout(t); };
  }, []);
  return <iframe ref={frame} className="plugin-check" title="Teste do app" aria-hidden tabIndex={-1} sandbox="allow-scripts allow-forms" src={src} />;
}

/** Quando a Emma cria ou muda um plug-in ou um app, a tela dele abre aqui, escondida, e o app toca nos botões. */
export function PluginChecker() {
  const [queue, setQueue] = useState<{ token: string; id?: string; name?: string }[]>([]);
  useEffect(() => {
    const off = onEvent((e) => {
      if (e.type === "plugin_check") setQueue((q) => [...q, { token: e.token, id: e.id }]);
      if (e.type === "app_check") setQueue((q) => [...q, { token: e.token, name: e.name }]);
    });
    call("plugin_checker", { on: true }).catch(() => {});
    return () => void off.then((f) => f());
  }, []);
  const now = queue[0];
  if (!now) return null;
  const done = (report?: PluginCheck) => {
    setQueue((q) => q.filter((x) => x.token !== now.token));
    call("plugin_checked", { token: now.token, report }).catch(() => {});
  };
  return now.id ? <OneCheck key={now.token} id={now.id} onDone={done} /> : <AppCheck key={now.token} name={now.name!} onDone={done} />;
}

const BLANK_MANIFEST = JSON.stringify({
  id: "meu-plugin", name: "Meu plug-in", description: "O que ele faz", icon: "🧩", version: "1.0.0",
  permissions: ["storage"], settings: [],
  tools: [{ name: "ler", description: "Lê os itens guardados", input_schema: { type: "object", properties: {} },
            action: { kind: "storage_get", key: "itens" } }],
}, null, 2);
const BLANK_HTML = `<main class="screen">
  <header class="hero"><span class="hero-icon">🧩</span>
    <div><h1>Meu plug-in</h1><p class="dim">Edite este HTML do seu jeito.</p></div></header>
  <div class="panel">
    <p class="dim">A ponte é window.Lumna (storage, settings, http, notify) e o visual
    já vem do tema: classes .screen, .hero, .panel, .rows, .chips, .empty.</p>
    <button class="primary big" id="b">Guardar um item</button>
  </div>
  <ul class="rows" id="list"></ul>
</main>
<script>
async function show() {
  const items = (await Lumna.storage.get("itens")) || [];
  document.getElementById("list").innerHTML = items.map((i) => "<li class='row'>" + i + "</li>").join("");
}
document.getElementById("b").onclick = async () => {
  const items = (await Lumna.storage.get("itens")) || [];
  items.push("Item " + (items.length + 1));
  await Lumna.storage.set("itens", items); show();
};
show();
<\/script>`;

/** Quartel-general dos plug-ins: criar (com a Emma, na mão ou importando), ativar,
 *  configurar, editar, exportar e apagar. Personalização não mexe mais aqui. */
export function PluginsPage({ onOpen, onAskEmma, onError }: {
  onOpen: (p: Plugin) => void;
  onAskEmma: (idea: string) => void;
  onError: (e: unknown) => void;
}) {
  const { plugins, reload } = usePlugins(onError);
  const [open, setOpen] = useState<string>();
  const [idea, setIdea] = useState("");
  const [editing, setEditing] = useState<{ id?: string; manifest: string; html: string }>();
  const [ask, setAsk] = useState<Plugin>();
  const [error, setError] = useState("");
  const [ok, setOk] = useState("");
  const file = useRef<HTMLInputElement>(null);
  const act = (p: Promise<unknown>, done?: string) =>
    p.then(() => { setError(""); setOk(done ?? ""); reload(); }, (e) => { setOk(""); setError(String(e)); });

  const saveSettings = (p: Plugin, key: string, value: unknown) =>
    act(call("plugin_set_settings", { id: p.manifest.id, settings: { ...p.settings, [key]: value } }));

  async function edit(p: Plugin) {
    try {
      const pkg = await call<{ manifest: unknown; html: string }>("plugin_export", { id: p.manifest.id });
      setEditing({ id: p.manifest.id, manifest: JSON.stringify(pkg.manifest, null, 2), html: pkg.html });
    } catch (e) { setError(String(e)); }
  }
  async function exportPlugin(p: Plugin) {
    try {
      const pkg = await call<unknown>("plugin_export", { id: p.manifest.id });
      const url = URL.createObjectURL(new Blob([JSON.stringify(pkg, null, 2)], { type: "application/json" }));
      const a = document.createElement("a");
      a.href = url; a.download = `${p.manifest.id}.lumna-plugin.json`; a.click();
      URL.revokeObjectURL(url);
      setOk(`Pacote de "${p.manifest.name}" exportado.`);
    } catch (e) { setError(String(e)); }
  }
  async function importFile(f: File) {
    if (f.size > 2_000_000) return setError(`"${f.name}" é grande demais para ser um pacote de plug-in.`);
    try {
      const pkg = JSON.parse(await f.text());
      await act(call("plugin_import", { package: pkg }), "Plug-in importado e já aceso na Central.");
    } catch (e) { setError(e instanceof SyntaxError ? "Este arquivo não é um pacote JSON válido." : String(e)); }
  }
  function saveEditor() {
    if (!editing) return;
    let parsed: unknown;
    try { parsed = JSON.parse(editing.manifest); } catch { return setError("O manifesto não é um JSON válido."); }
    const p = editing.id
      ? call("plugin_update", { id: editing.id, manifest: parsed, html: editing.html })
      : call("plugin_create", { manifest: parsed, html: editing.html });
    act(p, editing.id ? "Plug-in atualizado." : "Plug-in criado e já aceso na Central.").then(() => setEditing(undefined));
  }

  return (
    <>
      <section className="setting plugin-create" aria-label="Criar plug-in">
        <h2>Criar um plug-in novo</h2>
        <p className="dim">Descreva a ideia do seu jeito e a Emma faz pra você, depois te conta o que ele faz. Ou crie na mão, ou importe um pacote.</p>
        <label>Sua ideia
          <input value={idea} placeholder="Ex.: um contador de dias sem fumar, com recorde"
            onChange={(e) => setIdea(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter" && idea.trim()) onAskEmma(idea.trim()); }} />
        </label>
        <div className="buttons start">
          <button className="primary" disabled={!idea.trim()} onClick={() => onAskEmma(idea.trim())}><MessageCircle /> Criar com a Emma</button>
          <button onClick={() => setEditing({ manifest: BLANK_MANIFEST, html: BLANK_HTML })}><Plus /> Criar na mão</button>
          <button onClick={() => file.current?.click()}><Upload /> Importar</button>
          <input ref={file} type="file" accept=".json,application/json" hidden aria-label="Arquivo do pacote do plug-in"
            onChange={(e) => { const f = e.target.files?.[0]; if (f) importFile(f); e.target.value = ""; }} />
        </div>
        {editing && (
          <div className="stack">
            <label>Manifesto (JSON)<textarea rows={12} value={editing.manifest} spellCheck={false}
              onChange={(e) => setEditing({ ...editing, manifest: e.target.value })} /></label>
            <label>HTML da tela<textarea rows={12} value={editing.html} spellCheck={false}
              onChange={(e) => setEditing({ ...editing, html: e.target.value })} /></label>
            <div className="buttons start">
              <button className="primary" onClick={saveEditor}>{editing.id ? "Salvar alterações" : "Criar plug-in"}</button>
              <button onClick={() => setEditing(undefined)}>Cancelar</button>
            </div>
          </div>
        )}
      </section>

      <section className="setting" aria-label="Seus plug-ins">
        <h2>Seus plug-ins</h2>
        <p className="dim">Aceso na Central entra também nas ferramentas da Emma; apagado some dos dois, mas continua aqui pra reativar.</p>
        {!plugins && <p className="dim" role="status">Carregando</p>}
        <ul className="plain tiles">
          {plugins?.map((p) => (
            <li key={p.manifest.id} className="tile plugin-tile" data-off={!p.enabled}>
              <div className="plugin-head">
                <span className="plugin-icon" aria-hidden>{p.manifest.icon}</span>
                <span className="grow">
                  <b>{p.manifest.name}</b>
                  <small>{p.manifest.description}</small>
                  <small>Pode: {permText(p)}{p.manifest.tools.length ? ` · ferramentas da Emma: ${p.manifest.tools.map((t) => t.name).join(", ")}` : ""}</small>
                </span>
                <label className="switch">
                  <input type="checkbox" checked={p.enabled} aria-label={`${p.enabled ? "Apagar" : "Acender"} ${p.manifest.name}`}
                    onChange={(e) => act(call("plugin_set_enabled", { id: p.manifest.id, enabled: e.target.checked }))} />
                  <span>{p.enabled ? "Aceso" : "Apagado"}</span>
                </label>
              </div>
              <div className="buttons start plugin-actions">
                <button disabled={!p.enabled} onClick={() => onOpen(p)}><Puzzle /> Abrir</button>
                {!!p.manifest.settings.length && (
                  <button aria-expanded={open === p.manifest.id} onClick={() => setOpen(open === p.manifest.id ? undefined : p.manifest.id)}>
                    {open === p.manifest.id ? "Fechar configurações" : "Configurar"}
                  </button>
                )}
                <button onClick={() => edit(p)}><Pencil /> Editar</button>
                <button onClick={() => exportPlugin(p)}><Download /> Exportar</button>
                <button className="danger-text" onClick={() => setAsk(p)}><Trash2 /> Apagar</button>
              </div>
              {open === p.manifest.id && (
                <div className="stack">
                  {p.manifest.settings.map((f) => (
                    <label key={f.key}>{f.label}
                      {f.kind === "boolean" ? (
                        <input type="checkbox" checked={!!p.settings[f.key]} onChange={(e) => saveSettings(p, f.key, e.target.checked)} />
                      ) : f.kind === "select" ? (
                        <select value={String(p.settings[f.key] ?? "")} onChange={(e) => saveSettings(p, f.key, e.target.value)}>
                          {(f.options ?? []).map((o) => <option key={o} value={o}>{o}</option>)}
                        </select>
                      ) : (
                        <input type={f.kind === "number" ? "number" : "text"} defaultValue={String(p.settings[f.key] ?? "")}
                          onBlur={(e) => saveSettings(p, f.key, f.kind === "number" ? Number(e.target.value) : e.target.value)} />
                      )}
                    </label>
                  ))}
                </div>
              )}
            </li>
          ))}
        </ul>
        {plugins && !plugins.length && <p className="dim">Nenhum plug-in instalado. Descreva uma ideia aqui em cima e a Emma cria o primeiro.</p>}
      </section>
      {ok && <p className="form-ok" role="status">{ok}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      {ask && (
        <Confirm text={`Apagar o plug-in "${ask.manifest.name}" e todos os dados dele?`} yes="Apagar"
          onNo={() => setAsk(undefined)}
          onYes={() => { const p = ask; setAsk(undefined); act(call("plugin_delete", { id: p.manifest.id })); }} />
      )}
    </>
  );
}
