import { ArrowUp, BookOpen, FileText, Plus, X, Check, Code, Download, GitCommitHorizontal, Play, Square, TriangleAlert } from "lucide-react";
import { Fragment, memo, ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { Action, Boot, call, Conversation, ConversationData, filesHidden, isAndroid, Project, ProjectData, Task, usd } from "./api";
import type { Live } from "./App";
import { ImportProvider } from "./Settings";
import type { Area } from "./Dots";
import { isImage, Picture, saveZip, ShowFolder, size } from "./Files";

const TOOLS: Record<string, string> = {
  write_file: "Gravou", copy_file: "Copiou", edit_file: "Editou", read_file: "Leu", list_files: "Olhou a pasta",
  start_work: "Abriu o trabalho", adjust_work: "Passou o recado para", pause_work: "Pausou", resume_work: "Retomou", update_memory: "Atualizou", save_records: "Gravou", read_records: "Consultou fichas", commit: "Fez o commit", search_memory: "Procurou na memória", remember: "Atualizou", look_workspace: "Analisou", send_to_code: "Mandou para o Code de", make_workspace: "Criou o workspace",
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
          <span><b>{a.ok ? TOOLS[a.tool] ?? a.tool : "Falhou"}</b> {a.tool === "commit" ? a.target.slice(0, 7) : a.target} <small>{a.detail}</small></span>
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
  if (t.status === "queued")
    return (
      <div className="working" role="status">
        <span>Na fila. Começa quando o pedido anterior terminar.</span>
        <button onClick={() => onStop(t)}>Tirar da fila</button>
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

const WRITES = ["write_file", "edit_file", "copy_file"];
const written = (actions: Action[]) => [...new Set(actions.filter((a) => a.ok && WRITES.includes(a.tool)).map((a) => a.target.replace(/\\/g, "/").replace(/^\.\//, "")))];
/** O index.html mais perto da raiz: é o app do projeto. */
export const siteOf = (files: string[]) => files.filter((p) => /(^|\/)index\.html$/i.test(p)).sort((a, b) => a.split("/").length - b.split("/").length)[0];

/** Página que mostra o que este trabalho fez. */
function appOf(actions: Action[], files: string[], area: string) {
  const wrote = written(actions);
  // Mexer só no CSS ou no script também é mexer no app: sobe até o index.html mais próximo.
  return wrote.map((p) => {
    if (/\.html?$/i.test(p)) return files.includes(p) ? p : undefined;
    if (!/\.(css|m?js|json|svg|png|jpe?g|webp|gif)$/i.test(p)) return undefined;
    for (let d = p.split("/").slice(0, -1); ; d = d.slice(0, -1)) {
      const at = [...d, "index.html"].join("/");
      if (files.includes(at)) return at;
      if (!d.length) return undefined;
    }
  }).find(Boolean) ?? (area === "code" && wrote.length ? siteOf(files) : undefined);
}

/** O app pronto chega como um cartão dela, logo abaixo da mensagem. */
function RunCard({ path, project, area, onOpen }: { path: string; project?: Project; area: string; onOpen: (path: string) => void }) {
  const title = area === "code" ? "Rodar projeto" : "Abrir o app";
  return (
    <button className="run-card" aria-label={title} onClick={() => onOpen(path)}>
      <i><Play /></i>
      <span className="grow"><b>{title}</b><small>{path.split("/").slice(-2, -1)[0] ?? project?.name}, pronto para testar aqui</small></span>
    </button>
  );
}

/** Textos e diferenças do que este trabalho gravou. */
function Results({ actions, files, onOpen, onCommit }: { actions: Action[]; files: string[]; onOpen: (path: string) => void; onCommit: (id: string) => void }) {
  const texts = written(actions).filter((p) => /\.(md|markdown|txt)$/i.test(p) && files.includes(p));
  const commit = actions.find((a) => a.ok && a.tool === "commit");
  if (!texts.length && !commit) return null;
  return (
    <div className="results">
      {texts.slice(0, 3).map((p) => <button key={p} onClick={() => onOpen(p)}><BookOpen /> Ler {p.split("/").pop()}</button>)}
      {texts.length > 3 && <small>e mais {texts.length - 3} em Arquivos</small>}
      {commit && <button onClick={() => onCommit(commit.target)}><GitCommitHorizontal /> Ver diferenças</button>}
    </div>
  );
}

/** Entrega da área Chat: os arquivos que estão mesmo no disco, prontos para levar. */
function Delivery({ project, data, onError }: { project: Project; data: ProjectData; onError: (e: unknown) => void }) {
  const [saved, setSaved] = useState(false);
  const files = data.files.filter((f) => f.path !== "Memória do projeto.md" && !f.path.startsWith("Fichas/") && f.path !== "Memória do Code.md" && !f.path.startsWith("Anexos/"));
  if (!files.length) return null;
  return (
    <section className="delivery" aria-label="Arquivos para baixar">
      <p><Check /> Arquivos verificados</p>
      <div>
        <span className="grow"><b>{project.name}.zip</b><small>{files.length === 1 ? "1 arquivo" : `${files.length} arquivos`}, {size(files.reduce((n, f) => n + f.size, 0))}{saved ? ", salvo" : ""}</small></span>
        <button className="primary" onClick={() => saveZip(project, true).then(setSaved, onError)}><Download /> Baixar</button>
      </div>
    </section>
  );
}

const DONE: Record<string, string> = { done: "Pronto", failed: "Falhou", stopped: "Parado", interrupted: "Interrompido", paused_budget: "Pausado no limite" };

/** Um trabalho em segundo plano, no ponto da conversa em que começou. */
function Work({ t, actions, live, children, ...on }: { t: Task; actions: Action[]; live?: Live[string]; children?: ReactNode } & Foot) {
  return (
    <section className="work" data-status={t.status} aria-label={`Trabalho: ${t.request.split("\n")[0]}`}>
      <header><strong>{t.request.split("\n")[0]}</strong>{DONE[t.status] && <small>{DONE[t.status]}, {usd(t.cost_usd)}</small>}</header>
      <Receipts actions={actions} />
      <TaskFoot t={t} live={live} {...on} />
      {children}
    </section>
  );
}

type Props = {
  boot: Boot; conv?: Conversation; data?: ConversationData; live: Live;
  onSend: (text: string, profile: string, files: File[]) => Promise<void>;
  onResume: (t: Task, extra: number) => void; onStop: (t: Task) => void; onSettings: () => void;
  area: Area; project?: Project; info?: ProjectData; nav: ReactNode; bar?: ReactNode; onCommit: (id: string) => void; onCode: (workspace: string) => void; onError: (e: unknown) => void;
  onOpen: (path: string) => void; reload: () => Promise<void>;
};

const IDEAS: Record<Area, string[]> = {
  chat: ["Me ajuda a pensar numa ideia", "Escreve um conto pra mim", "Faz uma calculadora"],
  projetos: ["Onde paramos?", "Escreve o próximo capítulo", "Faz um app pra mim"],
  code: ["Onde paramos?", "Explica esse código", "Faz um app pra mim"],
};
const WHERE: Record<Area, string> = { chat: "no Chat", projetos: "em Projetos", code: "no Code" };
const hour = (at: string) => new Date(at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
const hello = () => { const h = new Date().getHours(); return h < 5 ? "Ainda de pé?" : h < 12 ? "Bom dia" : h < 18 ? "Boa tarde" : "Boa noite"; };

/** Os anexos vêm no fim do texto, uma linha para cada. */
export function split(text: string) {
  const at = text.search(/(\n\n|^)(\[Anexo: [^\n]+\]\n?)+$/);
  return at < 0 ? { said: text, files: [] } : { said: text.slice(0, at), files: [...text.slice(at).matchAll(/\[Anexo: ([^\n]+)\]/g)].map((m) => m[1]) };
}

function Mine({ text, at, project, onOpen }: { text: string; at: string; project?: Project; onOpen: (path: string) => void }) {
  const { said, files } = split(text);
  return (
    <div className="mine">
      {!!files.length && project && (
        <div className="sent">
          {files.map((p) => (
            <button key={p} data-image={isImage(p)} aria-label={`Abrir ${p.split("/").pop()}`} onClick={() => onOpen(p)}>
              {isImage(p) ? <Picture project={project.id} path={p} side={640} /> : <><FileText /> <span>{p.split("/").pop()}</span></>}
            </button>
          ))}
        </div>
      )}
      {said}<time>{hour(at)}</time>
    </div>
  );
}

/** Arquivo escolhido que ainda não foi mandado. */
function Pending({ file, onRemove }: { file: File; onRemove: () => void }) {
  const [src, setSrc] = useState("");
  useEffect(() => {
    if (!file.type.startsWith("image/")) return;
    const r = new FileReader();
    r.onload = () => setSrc(String(r.result));
    r.readAsDataURL(file);
    return () => { r.onload = null; };
  }, [file]);
  return (
    <li>
      {src ? <img src={src} alt="" /> : <FileText />}
      <span>{file.name}<small>{size(file.size)}</small></span>
      <button type="button" className="icon" aria-label={`Tirar ${file.name}`} onClick={onRemove}><X /></button>
    </li>
  );
}

export default function Chat({ boot, conv, data, live, onSend, onResume, onStop, onSettings, onOpen, onCommit, onCode, onError, reload, area, project, info, nav, bar }: Props) {
  const files = info?.files.map((f) => f.path) ?? [];
  const [profile, setProfile] = useState(conv?.profile_id ?? (boot.profiles.find((p) => area === "code" && p.key === "code") ?? boot.profiles[0])?.id);
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [limit, setLimit] = useState(false);
  const [sending, setSending] = useState(false);
  const [attached, setAttached] = useState<File[]>([]);
  const pick = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const stick = useRef(true);

  useLayoutEffect(() => {
    if (stick.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [data, live]);
  useEffect(() => {
    const a = field.current;
    if (!a) return;
    a.style.height = "auto";
    a.style.height = Math.min(a.scrollHeight, 220) + "px";
  }, [text]);

  const model = boot.models.find((m) => m.id === boot.profiles.find((p) => p.id === profile)?.model_id);
  const provider = boot.providers.find((p) => p.id === model?.provider_id);
  const ready = provider && (provider.has_key || provider.kind === "openai");

  const spent = data?.tasks.reduce((n, t) => n + t.cost_usd, 0) ?? 0;
  const foot = { boot, reload, onResume, onStop };

  function add(list: FileList | null) {
    const got = [...(list ?? [])];
    const big = got.find((f) => f.size > 20_000_000);
    setError(big ? `"${big.name}" passa de 20 MB, o máximo para anexar.` : "");
    setAttached((a) => [...a, ...got.filter((f) => f.size <= 20_000_000)]);
    field.current?.focus();
  }

  async function send() {
    const t = text.trim();
    if ((!t && !attached.length) || sending) return;
    setSending(true);
    setError("");
    stick.current = true;
    try {
      await onSend(t, profile, attached);
      setText("");
      setAttached([]);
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
                  <div className="chips">{IDEAS[area].map((i) => <button key={i} onClick={() => { setText(i); field.current?.focus(); }}>{i}</button>)}</div>
                </>
              ) : (
                <><p>Falta a chave de API para eu acordar.</p><button className="primary" onClick={onSettings}>Cadastrar chave</button><ImportProvider reload={reload} /></>
              )}
              {filesHidden() && <ShowFolder />}
            </div>
          )}
          {data?.messages.map((m) => {
            if (m.role === "user") return <Mine key={m.id} text={m.text} at={m.created_at} project={project} onOpen={onOpen} />;
            const t = data.tasks.find((x) => x.id === m.task_id);
            const l = m.task_id ? live[m.task_id] : undefined;
            const acts = data.actions.filter((a) => a.task_id === m.task_id);
            const app = t?.parent_id && t.status === "done" ? appOf(acts, files, t.area) : undefined;
            const run = app && <RunCard path={app} project={project} area={t!.area} onOpen={onOpen} />;
            const results = t?.parent_id && t.status === "done" && (
              <>
                <Results actions={acts} files={files} onOpen={onOpen} onCommit={onCommit} />
                {project?.kind === "chat" && info && acts.some((a) => a.ok && WRITES.includes(a.tool)) && <Delivery project={project} data={info} onError={onError} />}
              </>
            );
            if (m.role === "work") {
              const told = data.messages.some((x) => x.role === "assistant" && x.task_id === m.task_id);
              return t && <Fragment key={m.id}><Work t={t} live={l} actions={acts} {...foot}>{!told && results}</Work>{!told && run}</Fragment>;
            }
            // O aviso de pronto: os recibos e o gasto já estão no cartão do trabalho.
            if (t?.parent_id) return <Fragment key={m.id}><article className="hers bubble"><Text text={m.text} />{results}<time>{hour(m.created_at)}</time></article>{run}</Fragment>;
            return (
              <article key={m.id} className="hers bubble">
                <Text text={l?.text ?? m.text} />
                {/* O trabalho aberto já aparece no próprio cartão, logo abaixo. */}
                <Receipts actions={acts.filter((a) => !(a.ok && a.tool === "start_work"))} />
                {acts.filter((a) => a.ok && a.tool === "send_to_code").map((a) => <div key={a.id} className="results"><button onClick={() => onCode(a.target)}><Code /> Ver no Code</button></div>)}
                {t && <TaskFoot t={t} live={l} {...foot} />}
                <time>{hour(m.created_at)}</time>
              </article>
            );
          })}
        </div>
      </div>
      {bar}
      {nav}
      <form className="composer" onSubmit={(e) => { e.preventDefault(); send(); }}>
        {error && <p className="form-error" role="alert">{error}</p>}
        {!!attached.length && <ul className="pending" aria-label="Anexos">{attached.map((f, i) => <Pending key={`${i}${f.name}${f.size}`} file={f} onRemove={() => setAttached(attached.filter((x) => x !== f))} />)}</ul>}
        <div className="box">
          <input ref={pick} type="file" multiple hidden aria-label="Arquivos para anexar" onChange={(e) => { add(e.target.files); e.target.value = ""; }} />
          <button type="button" className="icon attach" aria-label="Anexar" title="Anexar imagem ou arquivo" onClick={() => pick.current?.click()}><Plus /></button>
          <textarea ref={field} rows={1} value={text} placeholder={`Escreva para a Emma ${WHERE[area]}`} aria-label="Mensagem" onChange={(e) => setText(e.target.value)}
            onPaste={(e) => { if (e.clipboardData.files.length) { e.preventDefault(); add(e.clipboardData.files); } }}
            onKeyDown={(e) => { if (!isAndroid && e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(); } }} />
          <button className="send" aria-label="Enviar" disabled={(!text.trim() && !attached.length) || sending}><ArrowUp /></button>
        </div>
        <button type="button" className="spent" aria-expanded={limit} title="Perfil e limite de gasto" onClick={() => setLimit(!limit)}>
          Perfil {boot.profiles.find((p) => p.id === profile)?.name}, {model ? model.name.replace(/^claude-/, "") : "sem modelo"}, {usd(spent)} aqui
        </button>
        {limit && (
          <div className="options">
            <div className="chips" role="radiogroup" aria-label="Perfil">
              {boot.profiles.map((p) => <button type="button" key={p.id} role="radio" aria-checked={p.id === profile} onClick={() => setProfile(p.id)}>{p.name}</button>)}
            </div>
            <Limit boot={boot} reload={reload} onDone={() => setLimit(false)} />
          </div>
        )}
      </form>
    </>
  );
}
