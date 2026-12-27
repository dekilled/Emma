import { open, save } from "@tauri-apps/plugin-dialog";
import { readFile, writeFile } from "@tauri-apps/plugin-fs";
import { Download, FileUp, Pin, Plus, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { call, Memory, MemoryItem, Project, ProjectData, Rec, usd } from "./api";
import { Field } from "./ui";

type Ask = (a: { text: string; yes: string; run: () => void }) => void;
type Props = { project: Project; data: ProjectData; reload: () => Promise<void>; onError: (e: unknown) => void; onClose: () => void; onAsk: Ask };

const STATUS = { running: "Rodando", done: "Pronta", failed: "Falhou", stopped: "Parada", interrupted: "Interrompida", paused_budget: "Pausada no limite" };
const TABS = ["Memória", "Fichas", "Arquivos", "Tarefas"] as const;

const toB64 = (b: Uint8Array) => {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
};
const fromB64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

export default function Panel(p: Props) {
  const [tab, setTab] = useState<(typeof TABS)[number]>("Memória");
  return (
    <aside className="panel" aria-label="Projeto">
      <header>
        <div className="tabs" role="tablist">
          {TABS.map((t) => <button key={t} role="tab" aria-selected={t === tab} onClick={() => setTab(t)}>{t}</button>)}
        </div>
        <button className="icon" aria-label="Fechar painel" onClick={p.onClose}><X /></button>
      </header>
      <div className="panel-body">
        {tab === "Memória" && <MemoryTab {...p} />}
        {tab === "Fichas" && <Records {...p} />}
        {tab === "Arquivos" && <Files {...p} />}
        {tab === "Tarefas" && (
          <>
            <p className="dim">{usd(p.data.spending.project)} neste projeto, {usd(p.data.spending.total)} no total.</p>
            <ul className="plain">
              {p.data.tasks.map((t) => (
                <li key={t.id} className="task" data-status={t.status}>
                  <b>{STATUS[t.status]}</b><span>{t.request}</span>
                  <small>{new Date(t.created_at).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" })}, {usd(t.cost_usd)}</small>
                </li>
              ))}
            </ul>
            {!p.data.tasks.length && <p className="dim">Nenhuma tarefa ainda.</p>}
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

function MemoryTab({ project, data, reload, onError }: Props) {
  const [novo, setNovo] = useState("");
  const set = (k: keyof Memory) => (v: string) =>
    call("memory_save", { project_id: project.id, memory: { ...data.memory, [k]: v } }).then(reload).catch(onError);
  const item = (i: MemoryItem) => call("memory_item_save", { item: i }).then(reload).catch(onError);
  const del = (id: string) => call("delete", { table: "memory_items", id }).then(reload).catch(onError);
  const list = (done: boolean) => data.items.filter((i) => i.done === done).map((i) => (
    <li key={i.id} className="check">
      <label><input type="checkbox" checked={i.done} onChange={() => item({ ...i, done: !i.done })} /><span>{i.text}</span></label>
      <button className="icon quiet" aria-label={`Apagar ${i.text}`} onClick={() => del(i.id)}><Trash2 /></button>
    </li>
  ));
  return (
    <>
      <Field label="Onde paramos"><Auto value={data.memory.where_stopped} onSave={set("where_stopped")} placeholder="A Emma preenche conforme trabalha" /></Field>
      <Field label="Status"><Auto value={data.memory.status} onSave={set("status")} placeholder="Ainda sem status" /></Field>
      <h3>Pendente</h3>
      <ul className="plain">{list(false)}</ul>
      <form className="inline" onSubmit={(e) => { e.preventDefault(); if (novo.trim()) { item({ id: "", project_id: project.id, text: novo.trim(), done: false }); setNovo(""); } }}>
        <input value={novo} onChange={(e) => setNovo(e.target.value)} placeholder="Novo item" aria-label="Novo item pendente" />
        <button className="icon" aria-label="Adicionar item"><Plus /></button>
      </form>
      <h3>Feito</h3>
      <ul className="plain">{list(true)}</ul>
      <Field label="Instruções de trabalho" hint="Combinados que valem para todo o projeto.">
        <Auto rows={5} value={data.memory.work_instructions} onSave={set("work_instructions")} placeholder="Como vocês combinaram de trabalhar" />
      </Field>
    </>
  );
}

function Records({ project, data, reload, onError, onAsk }: Props) {
  const blank: Rec = { id: "", project_id: project.id, kind: "personagem", name: "", content: "" };
  const [edit, setEdit] = useState<Rec>();
  if (edit)
    return (
      <form className="stack" onSubmit={(e) => { e.preventDefault(); call("record_save", { record: edit }).then(reload).then(() => setEdit(undefined)).catch(onError); }}>
        <Field label="Tipo"><input value={edit.kind} onChange={(e) => setEdit({ ...edit, kind: e.target.value })} /></Field>
        <Field label="Nome"><input autoFocus value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} /></Field>
        <Field label="Conteúdo"><textarea rows={12} value={edit.content} onChange={(e) => setEdit({ ...edit, content: e.target.value })} /></Field>
        <div className="buttons">
          {edit.id && <button type="button" className="danger" onClick={() => onAsk({ text: `Apagar a ficha "${edit.name}"?`, yes: "Apagar ficha", run: () => call("delete", { table: "records", id: edit.id }).then(reload).then(() => setEdit(undefined)).catch(onError) })}>Apagar</button>}
          <button type="button" onClick={() => setEdit(undefined)}>Cancelar</button>
          <button className="primary">Salvar ficha</button>
        </div>
      </form>
    );
  return (
    <>
      <button onClick={() => setEdit(blank)}><Plus /> Nova ficha</button>
      {!data.records.length && <p className="dim">Personagens, lugares, regras e decisões ficam aqui. A Emma cria e atualiza as fichas enquanto trabalha.</p>}
      <ul className="plain">
        {data.records.map((r) => (
          <li key={r.id}><button className="card" onClick={() => setEdit(r)}><b>{r.name}</b> <small>{r.kind}</small><span>{r.content}</span></button></li>
        ))}
      </ul>
    </>
  );
}

function Files({ project, data, reload, onError }: Props) {
  const [file, setFile] = useState<{ path: string; text: string; saved: string }>();
  async function importar() {
    const got = await open({ multiple: true });
    for (const f of [got ?? []].flat()) {
      const name = decodeURIComponent(f).split(/[\\/:]/).pop() || "arquivo";
      await call("file_import", { project_id: project.id, path: name, base64: toB64(await readFile(f)) });
    }
    await reload();
  }
  async function exportar() {
    const to = await save({ defaultPath: `${project.name}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (to) await writeFile(to, fromB64(await call<string>("project_export", { id: project.id })));
  }
  if (file)
    return (
      <div className="stack">
        <b className="path">{file.path}</b>
        <textarea className="editor" value={file.text} aria-label={`Conteúdo de ${file.path}`} onChange={(e) => setFile({ ...file, text: e.target.value })} />
        <div className="buttons">
          <button onClick={() => setFile(undefined)}>{file.text === file.saved ? "Voltar" : "Descartar mudanças"}</button>
          <button className="primary" disabled={file.text === file.saved}
            onClick={() => call("file_write", { project_id: project.id, path: file.path, content: file.text }).then(reload).then(() => setFile(undefined)).catch(onError)}>Salvar arquivo</button>
        </div>
      </div>
    );
  return (
    <>
      <div className="buttons start">
        <button onClick={() => importar().catch(onError)}><FileUp /> Importar</button>
        <button onClick={() => exportar().catch(onError)}><Download /> Exportar zip</button>
      </div>
      <p className="dim path">{project.folder}</p>
      {data.files.length > 0 && <p className="dim">O alfinete marca um arquivo-base: a Emma o consulta em toda tarefa.</p>}
      <ul className="plain">
        {data.files.map((f) => {
          const base = data.base_files.includes(f.path);
          return (
            <li key={f.path} className="file">
              <button className="row" onClick={() => call<string>("file_read", { project_id: project.id, path: f.path }).then((text) => setFile({ path: f.path, text, saved: text })).catch(onError)}>
                {f.path} <small>{f.size < 1024 ? `${f.size} B` : `${Math.round(f.size / 1024)} KB`}</small>
              </button>
              <button className="icon pin" aria-pressed={base} aria-label={`Arquivo-base: ${f.path}`} onClick={() => call("file_base", { project_id: project.id, path: f.path, on: !base }).then(reload).catch(onError)}><Pin /></button>
            </li>
          );
        })}
      </ul>
      {!data.files.length && <p className="dim">Nenhum arquivo ainda. Peça um para a Emma ou importe.</p>}
    </>
  );
}
