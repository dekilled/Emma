import { ArrowUp, Check, Square, TriangleAlert } from "lucide-react";
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Action, Boot, Conversation, ConversationData, filesHidden, isAndroid, Task, usd } from "./api";
import type { Live } from "./App";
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

function TaskFoot({ t, live, onResume, onStop }: { t: Task; live?: Live[string]; onResume: (t: Task, extra: number) => void; onStop: (t: Task) => void }) {
  if (t.status === "running")
    return (
      <div className="working" role="status">
        <span className="pulse" aria-hidden />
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
          {t.status === "paused_budget" ? (
            <button className="primary" onClick={() => onResume(t, Math.max(0.1, t.limit_usd))}>Continuar com mais {usd(Math.max(0.1, t.limit_usd))}</button>
          ) : (
            <button className="primary" onClick={() => onResume(t, 0)}>Continuar de onde parou</button>
          )}
        </div>
      )}
      <small className="cost">{usd(t.cost_usd)}</small>
    </>
  );
}

const DONE: Record<string, string> = { done: "Pronto", failed: "Falhou", stopped: "Parado", interrupted: "Interrompido", paused_budget: "Pausado no limite" };

/** Um trabalho em segundo plano, no ponto da conversa em que começou. */
function Work({ t, actions, live, ...on }: { t: Task; actions: Action[]; live?: Live[string]; onResume: (t: Task, extra: number) => void; onStop: (t: Task) => void }) {
  return (
    <section className="work" data-status={t.status} aria-label={`Trabalho: ${t.request.split("\n")[0]}`}>
      <header><strong>{t.request.split("\n")[0]}</strong>{t.status !== "running" && <small>{DONE[t.status]}</small>}</header>
      <Receipts actions={actions} />
      <TaskFoot t={t} live={live} {...on} />
    </section>
  );
}

type Props = {
  boot: Boot; conv?: Conversation; data?: ConversationData; live: Live;
  onSend: (text: string, profile: string) => Promise<void>;
  onResume: (t: Task, extra: number) => void; onStop: (t: Task) => void; onSettings: () => void;
};

export default function Chat({ boot, conv, data, live, onSend, onResume, onStop, onSettings }: Props) {
  const [profile, setProfile] = useState(conv?.profile_id ?? boot.profiles[0]?.id);
  const [text, setText] = useState("");
  const [error, setError] = useState("");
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
              <h1>Oi! Cheguei.</h1>
              {ready ? <p>Me conta o que vamos fazer, ou pergunta onde paramos.</p> : (
                <><p>Falta a chave de API para eu acordar.</p><button className="primary" onClick={onSettings}>Cadastrar chave</button></>
              )}
              {filesHidden() && <ShowFolder />}
            </div>
          )}
          {data?.messages.map((m) => {
            if (m.role === "user") return <div key={m.id} className="mine">{m.text}</div>;
            const t = data.tasks.find((x) => x.id === m.task_id);
            const l = m.task_id ? live[m.task_id] : undefined;
            if (m.role === "work")
              return t && <Work key={m.id} t={t} live={l} actions={data.actions.filter((a) => a.task_id === t.id)} onResume={onResume} onStop={onStop} />;
            // O aviso de pronto: os recibos e o gasto já estão no cartão do trabalho.
            if (t?.parent_id) return <article key={m.id} className="hers"><Text text={m.text} /></article>;
            return (
              <article key={m.id} className="hers">
                <Text text={l?.text ?? m.text} />
                {/* O trabalho aberto já aparece no próprio cartão, logo abaixo. */}
                <Receipts actions={data.actions.filter((a) => a.task_id === m.task_id && !(a.ok && a.tool === "start_work"))} />
                {t && <TaskFoot t={t} live={l} onResume={onResume} onStop={onStop} />}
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
          <small>{model ? model.name : "sem modelo"}, até {usd(boot.task_limit_usd)} por tarefa</small>
        </div>
      </form>
    </>
  );
}
