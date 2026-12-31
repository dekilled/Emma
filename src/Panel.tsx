import { Plus, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { call, Memory, MemoryItem, Project, ProjectData, Rec, usd } from "./api";
import Files from "./Files";
import { Field } from "./ui";

type Ask = (a: { text: string; yes: string; run: () => void }) => void;
type Props = { onPreview: (path: string) => void; projects: Project[]; onProject: (p: Project) => void; project: Project; data: ProjectData; reload: () => Promise<void>; onError: (e: unknown) => void; onClose: () => void; onAsk: Ask; area: string };

const STATUS = { running: "Rodando", queued: "Na fila", done: "Pronta", failed: "Falhou", stopped: "Parada", interrupted: "Interrompida", paused_budget: "Pausada no limite" };
const TABS = ["Memória", "Fichas", "Arquivos", "Tarefas"] as const;

export default function Panel(p: Props) {
  const [tab, setTab] = useState<(typeof TABS)[number]>("Memória");
  // Conversa que terminou bem não é tarefa; o trabalho que ela abriu é.
  const tasks = p.data.tasks.filter((t) => t.parent_id || t.status !== "done");
  return (
    <aside className="panel" aria-label="Projeto">
      <header className="panel-project">
        <span className="moon" aria-hidden />
        <label>
          <span>Projeto</span>
          <select aria-label="Projeto mostrado" value={p.project.id} onChange={(e) => p.onProject(p.projects.find((x) => x.id === e.target.value)!)}>
            {p.projects.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
          </select>
        </label>
        <button className="icon" aria-label="Fechar painel" onClick={p.onClose}><X /></button>
      </header>
      <header>
        <div className="tabs" role="tablist">
          {TABS.map((t) => <button key={t} role="tab" aria-selected={t === tab} onClick={() => setTab(t)}>{t}</button>)}
        </div>
      </header>
      <div className="panel-body">
        {p.data.sync_error && <p className="form-error" role="alert">A pasta do projeto não pôde ser atualizada: {p.data.sync_error}</p>}
        {tab === "Memória" && <MemoryTab key={p.area} {...p} />}
        {tab === "Fichas" && <Records {...p} />}
        {tab === "Arquivos" && <Files {...p} />}
        {tab === "Tarefas" && (
          <>
            <section className="section-card stack" style={{ gap: 4 }}>
              <h3 className="section-label">Gasto</h3>
              <p>{usd(p.data.spending.project)} neste projeto · {usd(p.data.spending.total)} no total</p>
            </section>
            <ul className="plain">
              {tasks.map((t) => (
                <li key={t.id} className="task" data-status={t.status}>
                  <b>{STATUS[t.status]}</b><span>{t.request.split("\n")[0]}</span>
                  <small>{new Date(t.created_at).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" })}, {usd(t.cost_usd)}</small>
                </li>
              ))}
            </ul>
            {!tasks.length && <div className="empty-note"><b>Nenhuma tarefa ainda</b><span>Os trabalhos que a Emma abrir aparecem aqui.</span></div>}
          </>
        )}
      </div>
    </aside>
  );
}

/** Salva ao sair do campo, sem apagar o que a Emma escreveu enquanto isso. */
function Auto({ value, onSave, rows = 3, placeholder }: { value: string; onSave: (v: string) => void; rows?: number; placeholder?: string }) {
  const [v, setV] = useState(value);
  const [touched, setTouched] = useState(false);
  useEffect(() => { if (!touched) setV(value); }, [value, touched]);
  return (
    <textarea rows={rows} value={v} placeholder={placeholder} onChange={(e) => { setTouched(true); setV(e.target.value); }}
      onBlur={() => { if (touched && v !== value) onSave(v); setTouched(false); }} />
  );
}

function MemoryTab({ project, data, reload, onError, area }: Props) {
  // O Code tem a própria memória; as outras áreas veem só o resumo dela.
  const code = area === "code";
  const [owner, memory, items] = code ? [`${project.id}:code`, data.code_memory, data.code_items] : [project.id, data.memory, data.items];
  const [novo, setNovo] = useState("");
  const set = (k: keyof Memory) => (v: string) =>
    call("memory_save", { project_id: owner, memory: { ...memory, [k]: v } }).then(reload).catch(onError);
  const item = (i: MemoryItem) => call("memory_item_save", { item: i }).then(reload).catch(onError);
  const del = (id: string) => call("delete", { table: "memory_items", id }).then(reload).catch(onError);
  const list = (done: boolean) => items.filter((i) => i.done === done).map((i) => (
    <li key={i.id} className="check">
      <label><input type="checkbox" checked={i.done} onChange={() => item({ ...i, done: !i.done })} /><span>{i.text}</span></label>
      <button className="icon quiet" aria-label={`Apagar ${i.text}`} onClick={() => del(i.id)}><Trash2 /></button>
    </li>
  ));
  const pending = items.filter((i) => !i.done).length;
  const done = items.length - pending;
  return (
    <>
      {project.closed && <p className="dim">Memória fechada: não sai deste projeto.</p>}
      {code && <p className="dim">Memória do Code. Fora daqui a Emma vê só o que está pronto, o que falta e onde parou.</p>}
      <section className="section-card stack">
        <h3 className="section-label">Onde estamos</h3>
        <Field label="Onde paramos"><Auto value={memory.where_stopped} onSave={set("where_stopped")} placeholder="A Emma preenche conforme trabalha" /></Field>
        <Field label="Status"><Auto value={memory.status} onSave={set("status")} placeholder="Ainda sem status" /></Field>
      </section>
      <section className="section-card stack">
        <div className="section-head"><h3 className="section-label grow">Pendente</h3><span className="count-badge">{pending}</span></div>
        {pending ? <ul className="plain">{list(false)}</ul> : <p className="dim">Nada pendente. Bom sinal.</p>}
        <form className="add-row" style={{ marginTop: 0 }} onSubmit={(e) => { e.preventDefault(); if (novo.trim()) { item({ id: "", project_id: owner, text: novo.trim(), done: false }); setNovo(""); } }}>
          <input value={novo} onChange={(e) => setNovo(e.target.value)} placeholder="Novo item" aria-label="Novo item pendente" />
          <button className="primary" aria-label="Adicionar item"><Plus /></button>
        </form>
      </section>
      <section className="section-card stack">
        <div className="section-head"><h3 className="section-label grow">Feito</h3><span className="count-badge">{done}</span></div>
        {done ? <ul className="plain">{list(true)}</ul> : <p className="dim">Nada marcado como feito ainda.</p>}
      </section>
      <section className="section-card stack">
        <h3 className="section-label">Combinados</h3>
        <Field label="Instruções de trabalho" hint="Combinados que valem para todo o projeto.">
          <Auto rows={5} value={memory.work_instructions} onSave={set("work_instructions")} placeholder="Como vocês combinaram de trabalhar" />
        </Field>
      </section>
    </>
  );
}

const ALL = "";

function Records({ project, data, reload, onError, onAsk }: Props) {
  const stories = [...new Set(data.records.map((r) => r.story).filter(Boolean))];
  const [pick, setPick] = useState<string>();
  const story = pick !== undefined && (pick === ALL || stories.includes(pick)) ? pick : stories[0] ?? ALL;
  const [edit, setEdit] = useState<Rec>();
  if (edit)
    return (
      <form className="section-card stack" onSubmit={(e) => { e.preventDefault(); call("record_save", { record: edit }).then(reload).then(() => { setPick(edit.story.trim()); setEdit(undefined); }).catch(onError); }}>
        <Field label="História" hint="Vazio quando vale para o projeto inteiro.">
          <input list="historias" value={edit.story} onChange={(e) => setEdit({ ...edit, story: e.target.value })} />
        </Field>
        <datalist id="historias">{stories.map((s) => <option key={s} value={s} />)}</datalist>
        <Field label="Tipo"><input value={edit.kind} onChange={(e) => setEdit({ ...edit, kind: e.target.value })} /></Field>
        <Field label="Nome"><input value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} /></Field>
        <Field label="Conteúdo"><textarea rows={12} value={edit.content} onChange={(e) => setEdit({ ...edit, content: e.target.value })} /></Field>
        <div className="buttons">
          {edit.id && <button type="button" className="danger" onClick={() => onAsk({ text: `Apagar a ficha "${edit.name}"?`, yes: "Apagar ficha", run: () => call("delete", { table: "records", id: edit.id }).then(reload).then(() => setEdit(undefined)).catch(onError) })}>Apagar</button>}
          <button type="button" onClick={() => setEdit(undefined)}>Cancelar</button>
          <button className="primary">Salvar ficha</button>
        </div>
      </form>
    );
  const shown = data.records.filter((r) => r.story === story);
  return (
    <>
      <div className="records-head">
        {stories.length > 0 && (
          <div className="chips" role="radiogroup" aria-label="História">
            {stories.map((s) => <button key={s} role="radio" aria-checked={s === story} onClick={() => setPick(s)}>{s}</button>)}
            <button role="radio" aria-checked={story === ALL} onClick={() => setPick(ALL)}>Projeto inteiro</button>
          </div>
        )}
        <button className="primary" onClick={() => setEdit({ id: "", project_id: project.id, story, kind: "personagem", name: "", content: "" })}><Plus /> Nova ficha</button>
      </div>
      {!shown.length && <p className="dim">{stories.length ? "Nenhuma ficha que valha para o projeto inteiro." : "Personagens, lugares, regras e decisões ficam aqui, separados por história. A Emma cria e atualiza as fichas enquanto trabalha."}</p>}
      <ul className="plain">
        {shown.map((r) => (
          <li key={r.id}><button className="card" onClick={() => setEdit(r)}><span className="card-head"><b>{r.name}</b>{r.kind && <small className="kind-badge">{r.kind}</small>}</span><span>{r.content}</span></button></li>
        ))}
      </ul>
    </>
  );
}
