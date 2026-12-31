import { Plus, Puzzle, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { call, notifyUser, Plugin } from "./api";
import { Confirm } from "./ui";

export function usePlugins(onError: (e: unknown) => void) {
  const [plugins, setPlugins] = useState<Plugin[]>();
  const reload = useCallback(() => call<Plugin[]>("plugins_list").then(setPlugins, onError), [onError]);
  useEffect(() => { reload(); }, [reload]);
  return { plugins, reload };
}

const PERM: Record<string, string> = { storage: "guardar dados próprios", http: "acessar a internet", notify: "mandar notificação" };
export const permText = (p: Plugin) =>
  p.manifest.permissions.length ? p.manifest.permissions.map((x) => PERM[x] ?? x).join(", ") : "nenhuma permissão";

/** Dashboard da Central: só os ativos. */
export function PluginsDashboard({ onOpen, onManage, onError }: { onOpen: (p: Plugin) => void; onManage: () => void; onError: (e: unknown) => void }) {
  const { plugins } = usePlugins(onError);
  if (!plugins) return <p className="dim" role="status">Abrindo seus plug-ins</p>;
  const active = plugins.filter((p) => p.enabled);
  if (!active.length)
    return (
      <div className="empty">
        <span className="moon big" aria-hidden />
        <p>Nenhum plug-in ativo ainda. Peça pra Emma no Chat — “cria um plug-in de…” — ou crie o primeiro em Personalização.</p>
        <div className="buttons"><button className="primary" onClick={onManage}><Puzzle /> Gerenciar plug-ins</button></div>
      </div>
    );
  return (
    <>
      <div className="cards">
        {active.map((p) => (
          <button key={p.manifest.id} onClick={() => onOpen(p)}>
            <span className="plugin-icon" aria-hidden>{p.manifest.icon}</span>
            <span className="grow"><b>{p.manifest.name}</b><small>{p.manifest.description}</small></span>
          </button>
        ))}
      </div>
      <p className="dim">Ativar, configurar ou apagar fica em <button className="link" onClick={onManage}>Personalização</button>.</p>
    </>
  );
}

const THEME_VARS = ["--bg", "--raise", "--line", "--text", "--dim", "--accent", "--moon", "--on-moon", "--hers", "--bad", "--good", "--font"];

/** O HTML do plug-in recebe o tema e a ponte, e roda isolado: sem acesso ao app. */
function srcDoc(html: string) {
  const root = getComputedStyle(document.documentElement);
  const vars = THEME_VARS.map((v) => `${v}:${root.getPropertyValue(v)};`).join("");
  const theme = `<style>:root{${vars}--card:var(--hers);color-scheme:${document.documentElement.dataset.theme === "light" ? "light" : "dark"}}
    *{box-sizing:border-box}body{margin:0;padding:18px;background:var(--bg);color:var(--text);font:16px/1.55 var(--font),system-ui,sans-serif}
    h1{font-size:1.3rem;margin:0 0 14px}main{display:grid;gap:14px}.dim{color:var(--dim)}small{color:var(--dim);display:block}
    button{min-height:42px;padding:0 16px;border:1px solid var(--line);border-radius:12px;background:var(--accent);color:var(--on-moon);font:inherit;font-weight:600;cursor:pointer}
    button.quiet{background:transparent;color:var(--dim);border-color:transparent;font-weight:400}
    input,select,textarea{width:100%;min-height:42px;padding:9px 12px;border:1px solid var(--line);border-radius:12px;background:var(--raise);color:var(--text);font:inherit}
    form{display:grid;gap:10px}ul{list-style:none;margin:0;padding:0;display:grid;gap:10px}
    li{display:flex;align-items:center;gap:12px;padding:14px;border:1px solid var(--line);border-radius:16px;background:var(--card)}
    li.done{opacity:.55}.grow{flex:1;min-width:0}a{color:var(--accent)}</style>`;
  const bridge = `<script>
    let seq = 0; const pending = new Map();
    addEventListener("message", (e) => { const d = e.data; if (!d || d.lumna !== "result") return;
      const p = pending.get(d.id); if (!p) return; pending.delete(d.id);
      d.error ? p.reject(new Error(d.error)) : p.resolve(d.value); });
    const call = (method, params = {}) => new Promise((resolve, reject) => {
      const id = ++seq; pending.set(id, { resolve, reject });
      parent.postMessage({ lumna: "call", id, method, params }, "*"); });
    window.Lumna = { call,
      storage: { get: (key) => call("storage.get", { key }), set: (key, value) => call("storage.set", { key, value }),
        list: () => call("storage.list"), delete: (key) => call("storage.delete", { key }) },
      settings: () => call("settings.get"),
      http: (url) => call("http.get", { url }),
      notify: (title, body) => call("notify", { title, body }) };
  <\/script>`;
  return theme + bridge + html;
}

export function PluginScreen({ plugin, onError }: { plugin: Plugin; onError: (e: unknown) => void }) {
  const [html, setHtml] = useState<string>();
  const frame = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    call<{ html: string }>("plugin_html", { id: plugin.manifest.id }).then((r) => setHtml(r.html), onError);
  }, [plugin, onError]);
  useEffect(() => {
    const onMessage = async (e: MessageEvent) => {
      if (e.source !== frame.current?.contentWindow) return;
      const d = e.data as { lumna?: string; id?: number; method?: string; params?: object };
      if (d?.lumna !== "call" || !d.method) return;
      const reply = (value: unknown, error?: string) =>
        frame.current?.contentWindow?.postMessage({ lumna: "result", id: d.id, value, error }, "*");
      try {
        const value = await call<unknown>("plugin_bridge", { id: plugin.manifest.id, method: d.method, params: d.params ?? {} });
        const note = (value as { notify?: { title: string; body: string } })?.notify;
        if (note) notifyUser(note.title, note.body);
        reply(value);
      } catch (err) {
        reply(null, String(err));
      }
    };
    addEventListener("message", onMessage);
    return () => removeEventListener("message", onMessage);
  }, [plugin]);
  if (html === undefined) return <p className="dim" role="status">Abrindo {plugin.manifest.name}</p>;
  return <iframe ref={frame} className="plugin-frame" title={plugin.manifest.name} sandbox="allow-scripts" srcDoc={srcDoc(html)} />;
}

const BLANK_MANIFEST = JSON.stringify({
  id: "meu-plugin", name: "Meu plug-in", description: "O que ele faz", icon: "🧩", version: "1.0.0",
  permissions: ["storage"], settings: [],
  tools: [{ name: "ler", description: "Lê os itens guardados", input_schema: { type: "object", properties: {} },
            action: { kind: "storage_get", key: "itens" } }],
}, null, 2);
const BLANK_HTML = `<main>
  <h1>🧩 Meu plug-in</h1>
  <p class="dim">Edite este HTML. A ponte é window.Lumna (storage, settings, http, notify)
  e as cores vêm do tema: var(--bg), var(--card), var(--text), var(--accent).</p>
  <button id="b">Guardar um item</button>
  <ul id="list"></ul>
</main>
<script>
async function show() {
  const items = (await Lumna.storage.get("itens")) || [];
  document.getElementById("list").innerHTML = items.map((i) => "<li>" + i + "</li>").join("");
}
document.getElementById("b").onclick = async () => {
  const items = (await Lumna.storage.get("itens")) || [];
  items.push("Item " + (items.length + 1));
  await Lumna.storage.set("itens", items); show();
};
show();
<\/script>`;

/** Gestão na Personalização: ativar, configurar, apagar e criar na mão. */
export function PluginsManage({ onError }: { onError: (e: unknown) => void }) {
  const { plugins, reload } = usePlugins(onError);
  const [open, setOpen] = useState<string>();
  const [creating, setCreating] = useState(false);
  const [manifest, setManifest] = useState(BLANK_MANIFEST);
  const [html, setHtml] = useState(BLANK_HTML);
  const [ask, setAsk] = useState<Plugin>();
  const [error, setError] = useState("");
  const act = (p: Promise<unknown>) => p.then(() => { setError(""); reload(); }, (e) => setError(String(e)));

  const saveSettings = (p: Plugin, key: string, value: unknown) =>
    act(call("plugin_set_settings", { id: p.manifest.id, settings: { ...p.settings, [key]: value } }));

  return (
    <section className="setting" aria-label="Plug-ins">
      <h2>Plug-ins</h2>
      <p className="dim">Mini-apps seus e da Emma, na Central. Ativo entra também nas ferramentas dela; desativado some dos dois.</p>
      {!plugins && <p className="dim" role="status">Carregando</p>}
      <ul className="plain tiles">
        {plugins?.map((p) => (
          <li key={p.manifest.id} className="tile plugin-tile">
            <div className="plugin-head">
              <span className="plugin-icon" aria-hidden>{p.manifest.icon}</span>
              <span className="grow">
                <b>{p.manifest.name}</b>
                <small>{p.manifest.description}</small>
                <small>Pode: {permText(p)}{p.manifest.tools.length ? ` · ferramentas da Emma: ${p.manifest.tools.map((t) => t.name).join(", ")}` : ""}</small>
              </span>
              <label className="switch">
                <input type="checkbox" checked={p.enabled} aria-label={`${p.enabled ? "Desativar" : "Ativar"} ${p.manifest.name}`}
                  onChange={(e) => act(call("plugin_set_enabled", { id: p.manifest.id, enabled: e.target.checked }))} />
                <span>{p.enabled ? "Ativo" : "Inativo"}</span>
              </label>
            </div>
            {!!p.manifest.settings.length && (
              <button className="quiet" aria-expanded={open === p.manifest.id} onClick={() => setOpen(open === p.manifest.id ? undefined : p.manifest.id)}>
                {open === p.manifest.id ? "Fechar configurações" : "Configurar"}
              </button>
            )}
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
            <button className="quiet danger-text" onClick={() => setAsk(p)}><Trash2 /> Apagar plug-in e dados</button>
          </li>
        ))}
      </ul>
      {plugins && !plugins.length && <p className="dim">Nenhum plug-in instalado. Peça pra Emma no Chat ou crie um aqui embaixo.</p>}
      {!creating ? (
        <button onClick={() => setCreating(true)}><Plus /> Criar plug-in na mão</button>
      ) : (
        <div className="stack">
          <label>Manifesto (JSON)<textarea rows={12} value={manifest} onChange={(e) => setManifest(e.target.value)} spellCheck={false} /></label>
          <label>HTML da tela<textarea rows={12} value={html} onChange={(e) => setHtml(e.target.value)} spellCheck={false} /></label>
          <div className="buttons start">
            <button className="primary" onClick={() => {
              let parsed: unknown;
              try { parsed = JSON.parse(manifest); } catch { return setError("O manifesto não é um JSON válido."); }
              act(call("plugin_create", { manifest: parsed, html })).then(() => setCreating(false));
            }}>Criar plug-in</button>
            <button onClick={() => setCreating(false)}>Cancelar</button>
          </div>
        </div>
      )}
      {error && <p className="form-error" role="alert">{error}</p>}
      {ask && (
        <Confirm text={`Apagar o plug-in "${ask.manifest.name}" e todos os dados dele?`} yes="Apagar"
          onNo={() => setAsk(undefined)}
          onYes={() => { const p = ask; setAsk(undefined); act(call("plugin_delete", { id: p.manifest.id })); }} />
      )}
    </section>
  );
}
