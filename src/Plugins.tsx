import { Download, MessageCircle, Pencil, Plus, Puzzle, Trash2, Upload } from "lucide-react";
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

const THEME_VARS = ["--bg", "--raise", "--line", "--text", "--dim", "--accent", "--moon", "--on-moon", "--hers", "--bad", "--good", "--font"];

/** O HTML do plug-in recebe o tema e a ponte, e roda isolado: sem acesso ao app.
 *  O fundo é transparente: quem aparece atrás é o papel de parede do Lumna. */
function srcDoc(html: string) {
  const root = getComputedStyle(document.documentElement);
  const vars = THEME_VARS.map((v) => `${v}:${root.getPropertyValue(v)};`).join("");
  const theme = `<style>:root{${vars}--card:color-mix(in oklab, var(--hers) 88%, transparent);
    --card-line:color-mix(in oklab, var(--line) 70%, transparent);color-scheme:${document.documentElement.dataset.theme === "light" ? "light" : "dark"}}
    *{box-sizing:border-box}html,body{background:transparent}
    body{margin:0;color:var(--text);font:16px/1.55 var(--font),system-ui,sans-serif;-webkit-tap-highlight-color:transparent}
    .screen{max-width:760px;margin:0 auto;padding:22px 18px calc(28px + env(safe-area-inset-bottom));display:grid;gap:18px;align-content:start;min-height:100dvh}
    main{display:grid;gap:16px;align-content:start}
    h1{font-size:1.7rem;line-height:1.15;margin:0}h2{font-size:.82rem;letter-spacing:.08em;text-transform:uppercase;color:var(--dim);margin:0 0 8px}
    p{margin:0}.dim{color:var(--dim)}small{color:var(--dim);display:block;line-height:1.4}
    .hero{display:flex;align-items:center;gap:14px}
    .hero-icon{font-size:2rem;width:58px;height:58px;flex:none;display:grid;place-items:center;border:1px solid var(--card-line);border-radius:18px;background:var(--card)}
    .hero-action{margin-left:auto}
    .panel{display:grid;gap:12px;padding:16px;border:1px solid var(--card-line);border-radius:20px;background:var(--card);backdrop-filter:blur(10px)}
    label{display:grid;gap:6px;font-weight:600}
    button{min-height:44px;padding:0 16px;border:1px solid var(--card-line);border-radius:14px;background:var(--card);color:var(--text);font:inherit;font-weight:600;cursor:pointer}
    button.primary{background:var(--accent);border-color:transparent;color:var(--on-moon)}
    button.big{min-height:52px;font-size:1.02rem;border-radius:16px}
    button.quiet{background:transparent;border-color:transparent;color:var(--dim);font-weight:500;padding:0 10px}
    button.danger{color:var(--bad)}
    button:active{transform:scale(.98)}
    input,select,textarea{width:100%;min-height:46px;padding:10px 13px;border:1px solid var(--card-line);border-radius:14px;background:color-mix(in oklab, var(--bg) 72%, transparent);color:var(--text);font:inherit}
    input:focus,select:focus,textarea:focus{outline:none;border-color:var(--moon);box-shadow:0 0 0 2px color-mix(in oklab, var(--moon) 45%, transparent)}
    form{display:grid;gap:12px}
    .chips{display:flex;flex-wrap:wrap;gap:8px}
    .chips button{min-height:36px;padding:0 13px;border-radius:999px;font-size:.9rem;color:var(--dim)}
    ul{list-style:none;margin:0;padding:0;display:grid;gap:10px}
    .rows li,.row{display:flex;align-items:center;gap:12px;padding:14px 16px;border:1px solid var(--card-line);border-radius:18px;background:var(--card);backdrop-filter:blur(10px)}
    li.done{opacity:.55}li.done b{text-decoration:line-through}
    .grow{flex:1;min-width:0;display:grid;gap:2px}
    .time{font-weight:700;color:var(--moon);font-variant-numeric:tabular-nums;flex:none}
    .group{display:grid;gap:2px}
    .empty[hidden]{display:none}.empty{display:grid;justify-items:center;gap:6px;text-align:center;padding:34px 20px;border:1px dashed var(--card-line);border-radius:20px}
    .empty-icon{font-size:2rem}
    .kicker{color:var(--moon);font-weight:700;text-transform:uppercase;letter-spacing:.06em;font-size:.72rem}
    .news-row b{font-size:1.05rem;line-height:1.35}
    a{color:var(--accent)}
    @media (prefers-reduced-motion: reduce){*{transition:none!important}}</style>`;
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
  if (html === undefined) return <p className="dim plugin-loading" role="status">Abrindo {plugin.manifest.name}</p>;
  return <iframe ref={frame} className="plugin-frame" title={plugin.manifest.name} sandbox="allow-scripts" srcDoc={srcDoc(html)} />;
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
