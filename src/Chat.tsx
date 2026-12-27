import { ArrowUp, BookOpen, Check, Play, Square, TriangleAlert } from "lucide-react";
import { memo, ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Action, Boot, call, Conversation, ConversationData, filesHidden, isAndroid, Task, usd } from "./api";
import type { Live } from "./App";
import { ImportProvider } from "./Settings";
import { ShowFolder } from "./Files";

const TOOLS: Record<string, string> = {
  write_file: "Gravou", edit_file: "Editou", read_file: "Leu", list_files: "Olhou a pasta",
  start_work: "Abriu o trabalho", adjust_work: "Passou o recado para", update_memory: "Atualizou", save_records: "Gravou", read_records: "Consultou fichas",
};

const Text = memo(({ text }: { text: string }) => (
  <Markdown remarkPlugins={[remarkGfm]} components={{ a: ({ children, href }) => <span title={href}>{children}</span>, img: ({ alt }) => <>{alt}</> }}>
    {text}
  </Markdown>
));

function Receipts({ actions }: { actions: Action[] }) {
  if (!actions.length) return null;
  const list = (
    <ul>
      {actions.map((a) => (
        <li key={a.id} data-ok={a.ok}>
          {a.ok ? <Check aria-label="Confirmado" /> : <TriangleAlert aria-label="Falhou" />}
          <span><b>{a.ok ? TOOLS[a.tool] ?? a.tool : "Falhou"}</b> {a.target} <small>{a.detail}</small></span>
        </li>
      ))}
    </ul>
  );
  const bad = actions.filter((a) => !a.ok).length;
  return (
    <details className="receipts" open={actions.length <= 4}>
      <summary>{actions.length === 1 ? "1 ação registrada" : `${actions.length} ações registradas`}{bad ? `, ${bad} com falha` : ""}</summary>
      {list}
    </details>
  );
}

/** Troca o valor em que cada trabalho pausa, sem sair da conversa. */
function Limit({ boot, reload, onDone }: { boot: Boot; reload: () => Promise<void>; onDone: (v?: number) => void }) {
  const [v, setV] = useState(boot.task_limit_usd.toLocaleString("pt-BR"));
  const [error, setError] = useState("");
  async function save() {
    const n = Number(v.replace(",", "."));
    try {
      await call("settings_save", { task_limit_usd: n, idle_secs: boot.idle_secs });
      await reload();
      onDone(n);
    } catch (e) {
      setError(String(e));
    }
  }
  return (
    <div className="limit">
      <label>Pausar cada trabalho em US$ <input inputMode="decimal" autoFocus value={v} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); save(); } }} /></label>
      <button type="button" onClick={() => onDone()}>Cancelar</button>
      <button type="button" className="primary" onClick={save}>Salvar</button>
      {error && <p className="form-error" role="alert">{error}</p>}
    </div>
  );
}

type Foot = { boot: Boot; reload: () => Promise<void>; onResume: (t: Task, extra: number) => void; onStop: (t: Task) => void };

function TaskFoot({ t, live, boot, reload, onResume, onStop }: { t: Task; live?: Live[string] } & Foot) {
  const [limit, setLimit] = useState(false);
  if (t.status === "running")
    return (
      <div className="working" role="status">
        <span className="phases" aria-hidden />
        <span>{live?.activity ?? "Trabalhando"}</span>
        <button onClick={() => onStop(t)}><Square /> Parar</button>
      </div>
    );
  return (
    <>
      {t.warning && <div className="note warn"><TriangleAlert /><p>{t.warning}</p></div>}
      {t.status !== "done" && (
        <div className="note">
          <p>{t.error}</p>
          {t.status !== "paused_budget" ? (
            <button className="primary" onClick={() => onResume(t, 0)}>Continuar de onde parou</button>
          ) : limit ? (
            <Limit boot={boot} reload={reload} onDone={(v) => { setLimit(false); if (v) onResume(t, v); }} />
          ) : (
            <>
              <button onClick={() => setLimit(true)}>Mudar o limite</button>
              <button className="primary" onClick={() => onResume(t, Math.max(0.1, boot.task_limit_usd))}>Continuar</button>
            </>
          )}
        </div>
      )}
    </>
  );
}

/** Abre ali mesmo o app ou os textos que este trabalho gravou. */
function Results({ actions, files, onOpen }: { actions: Action[]; files: string[]; onOpen: (path: string) => void }) {
  const wrote = [...new Set(actions.filter((a) => a.ok && (a.tool === "write_file" || a.tool === "edit_file")).map((a) => a.target.replace(/\\/g, "/").replace(/^\.\//, "")))];
  // Mexer só no CSS ou no script também é mexer no app: sobe até o index.html mais próximo.
  const app = wrote.map((p) => {
    if (/\.html?$/i.test(p)) return files.includes(p) ? p : undefined;
    if (!/\.(css|m?js|json|svg)$/i.test(p)) return undefined;
    for (let d = p.split("/").slice(0, -1); ; d = d.slice(0, -1)) {
      const at = [...d, "index.html"].join("/");
      if (files.includes(at)) return at;
      if (!d.length) return undefined;
    }
  }).find(Boolean);
  const texts = wrote.filter((p) => /\.(md|markdown|txt)$/i.test(p) && files.includes(p));
  if (!app && !texts.length) return null;
  return (
    <div className="results">
      {app && <button className="primary" onClick={() => onOpen(app)}><Play /> Abrir o app</button>}
      {texts.slice(0, 3).map((p) => <button key={p} onClick={() => onOpen(p)}><BookOpen /> Ler {p.split("/").pop()}</button>)}
      {texts.length > 3 && <small>e mais {texts.length - 3} em Arquivos</small>}
    </div>
  );
}

const DONE: Record<string, string> = { done: "Pronto", failed: "Falhou", stopped: "Parado", interrupted: "Interrompido", paused_budget: "Pausado no limite" };

/** Um trabalho em segundo plano, no ponto da conversa em que começou. */
function Work({ t, actions, live, children, ...on }: { t: Task; actions: Action[]; live?: Live[string]; children?: ReactNode } & Foot) {
  return (
    <section className="work" data-status={t.status} aria-label={`Trabalho: ${t.request.split("\n")[0]}`}>
      <header><strong>{t.request.split("\n")[0]}</strong>{t.status !== "running" && <small>{DONE[t.status]}, {usd(t.cost_usd)}</small>}</header>
      <Receipts actions={actions} />
      <TaskFoot t={t} live={live} {...on} />
      {children}
    </section>
  );
}

type Props = {
  boot: Boot; conv?: Conversation; data?: ConversationData; live: Live;
  onSend: (text: string, profile: string) => Promise<void>;
  onResume: (t: Task, extra: number) => void; onStop: (t: Task) => void; onSettings: () => void;
  files: string[]; onOpen: (path: string) => void; reload: () => Promise<void>;
};

const IDEAS = ["Onde paramos?", "Escreve uma história comigo", "Faz um app pra mim"];
const hello = () => { const h = new Date().getHours(); return h < 5 ? "Ainda de pé?" : h < 12 ? "Bom dia" : h < 18 ? "Boa tarde" : "Boa noite"; };

export default function Chat({ boot, conv, data, live, onSend, onResume, onStop, onSettings, files, onOpen, reload }: Props) {
  const [profile, setProfile] = useState(conv?.profile_id ?? boot.profiles[0]?.id);
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [limit, setLimit] = useState(false);
  const [sending, setSending] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const stick = useRef(true);

  useLayoutEffect(() => {
    if (stick.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [data, live]);
  useEffect(() => {
    const a = area.current;
    if (!a) return;
    a.style.height = "auto";
    a.style.height = Math.min(a.scrollHeight, 220) + "px";
  }, [text]);

  const model = boot.models.find((m) => m.id === boot.profiles.find((p) => p.id === profile)?.model_id);
  const provider = boot.providers.find((p) => p.id === model?.provider_id);
  const ready = provider && (provider.has_key || provider.kind === "openai");

  const spent = data?.tasks.reduce((n, t) => n + t.cost_usd, 0) ?? 0;
  const foot = { boot, reload, onResume, onStop };

  async function send() {
    const t = text.trim();
    if (!t || sending) return;
    setSending(true);
    setError("");
    stick.current = true;
    try {
      await onSend(t, profile);
      setText("");
    } catch (e) {
      setError(String(e));
    } finally {
      setSending(false);
    }
  }

  return (
    <>
      <div className="chat" ref={box} onScroll={(e) => { const b = e.currentTarget; stick.current = b.scrollHeight - b.scrollTop - b.clientHeight < 80; }}>
        <div className="thread">
          {!data?.messages.length && (
            <div className="hello">
              <span className="moon big" aria-hidden />
              <h1>{hello()}</h1>
              {ready ? (
                <>
                  <p>O que vamos fazer agora?</p>
                  <div className="chips">{IDEAS.map((i) => <button key={i} onClick={() => { setText(i); area.current?.focus(); }}>{i}</button>)}</div>
                </>
              ) : (
                <><p>Falta a chave de API para eu acordar.</p><button className="primary" onClick={onSettings}>Cadastrar chave</button><ImportProvider reload={reload} /></>
              )}
              {filesHidden() && <ShowFolder />}
            </div>
          )}
          {data?.messages.map((m) => {
            if (m.role === "user") return <div key={m.id} className="mine">{m.text}</div>;
            const t = data.tasks.find((x) => x.id === m.task_id);
            const l = m.task_id ? live[m.task_id] : undefined;
            const acts = data.actions.filter((a) => a.task_id === m.task_id);
            const results = t?.parent_id && t.status === "done" && <Results actions={acts} files={files} onOpen={onOpen} />;
            if (m.role === "work") {
              const told = data.messages.some((x) => x.role === "assistant" && x.task_id === m.task_id);
              return t && <Work key={m.id} t={t} live={l} actions={acts} {...foot}>{!told && results}</Work>;
            }
            // O aviso de pronto: os recibos e o gasto já estão no cartão do trabalho.
            if (t?.parent_id) return <article key={m.id} className="hers bubble"><Text text={m.text} />{results}</article>;
            return (
              <article key={m.id} className="hers bubble">
                <Text text={l?.text ?? m.text} />
                {/* O trabalho aberto já aparece no próprio cartão, logo abaixo. */}
                <Receipts actions={acts.filter((a) => !(a.ok && a.tool === "start_work"))} />
                {t && <TaskFoot t={t} live={l} {...foot} />}
              </article>
            );
          })}
        </div>
      </div>
      <form className="composer" onSubmit={(e) => { e.preventDefault(); send(); }}>
        {error && <p className="form-error" role="alert">{error}</p>}
        <div className="box">
          <textarea ref={area} rows={1} value={text} placeholder="Fala com a Emma" aria-label="Mensagem" onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (!isAndroid && e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(); } }} />
          <button className="send" aria-label="Enviar" disabled={!text.trim() || sending}><ArrowUp /></button>
        </div>
        <div className="under">
          <div className="profiles" role="radiogroup" aria-label="Perfil">
            {boot.profiles.map((p) => (
              <button type="button" key={p.id} role="radio" aria-checked={p.id === profile} onClick={() => setProfile(p.id)}>{p.name}</button>
            ))}
          </div>
          <button type="button" className="spent" aria-expanded={limit} title="Mudar o limite de gasto" onClick={() => setLimit(!limit)}>{model ? model.name.replace(/^claude-/, "") : "sem modelo"}, {usd(spent)} aqui</button>
        </div>
        {limit && <Limit boot={boot} reload={reload} onDone={() => setLimit(false)} />}
      </form>
    </>
  );
}
