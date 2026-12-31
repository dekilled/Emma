import { open, save } from "@tauri-apps/plugin-dialog";
import { readFile, writeFile } from "@tauri-apps/plugin-fs";
import { ArrowLeft, Download, EllipsisVertical, File, FilePlus, FileUp, Folder, FolderPlus, Pin } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { askFiles, call, filesHidden, Project, ProjectData } from "./api";
import { Confirm, Prompt, useBack } from "./ui";

type Props = { onPreview: (path: string) => void; project: Project; data: ProjectData; reload: () => Promise<void>; onError: (e: unknown) => void };
type Opened = { path: string; text: string; saved: string };
type Dialog = { title: string; value: string; options?: string[]; yes: string; run: (v: string) => Promise<unknown> };

export const toB64 = (b: Uint8Array) => {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
};
const fromB64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
/** Nome do arquivo escolhido, também quando o Android devolve um endereço content://. */
export const pickedName = (p: string) => {
  let name = p;
  try { name = decodeURIComponent(p); } catch { /* o nome tem um % de verdade */ }
  return name.split(/[\\/:]/).pop() || "arquivo";
};

const base = (p: string) => p.split("/").pop()!;
const parent = (p: string) => p.split("/").slice(0, -1).join("/");
const join = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
export const size = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${Math.round(n / 1024)} KB` : `${(n / 1048576).toFixed(1)} MB`);

/** Pergunta onde guardar e grava o zip. Limpo, leva só o que foi feito, sem os arquivos do app. */
export async function saveZip(project: Project, clean = false) {
  const to = await save({ defaultPath: `${project.name.replace(/[<>:"/\\|?*]/g, "-")}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
  if (to) await writeFile(to, fromB64(await call<string>("project_export", { id: project.id, clean })));
  return !!to;
}

/** Abre em tela cheia: markdown já formatado para ler, texto puro para editar. */
function Viewer({ file, onSave, onClose }: { file: Opened; onSave: (text: string) => Promise<void>; onClose: () => void }) {
  const md = /\.(md|markdown)$/i.test(file.path);
  const [text, setText] = useState(file.text);
  const [edit, setEdit] = useState(!file.text);
  const [leaving, setLeaving] = useState(false);
  const dirty = text !== file.saved;
  const leave = () => (dirty ? setLeaving(true) : onClose());
  useBack(!leaving, leave);
  return (
    <div className="viewer" role="dialog" aria-modal="true" aria-label={file.path}>
      <header>
        <button className="icon" aria-label="Voltar aos arquivos" onClick={leave}><ArrowLeft /></button>
        <strong title={file.path}>{base(file.path)}</strong>
        <button aria-pressed={edit} onClick={() => setEdit(!edit)}>{edit ? "Ler" : "Editar"}</button>
        {dirty && <button className="primary" onClick={() => onSave(text)}>Salvar</button>}
      </header>
      {edit ? (
        <textarea className="editor" value={text} aria-label={`Conteúdo de ${file.path}`} onChange={(e) => setText(e.target.value)} />
      ) : (
        <div className="page">
          {md ? (
            <article className="hers reading">
              <Markdown remarkPlugins={[remarkGfm]} components={{ a: ({ children, href }) => <span title={href}>{children}</span>, img: ({ alt }) => <>{alt}</> }}>{text}</Markdown>
            </article>
          ) : <pre>{text}</pre>}
        </div>
      )}
      {leaving && <Confirm text="Sair sem salvar o que você mudou neste arquivo?" yes="Sair sem salvar" onNo={() => setLeaving(false)} onYes={onClose} />}
    </div>
  );
}

export const isImage = (p: string) => /\.(png|jpe?g|webp|gif)$/i.test(p);

/** Imagem do projeto, já reduzida pelo núcleo para o tamanho pedido. */
export function Picture({ project, path, side, onError }: { project: string; path: string; side: number; onError?: (e: unknown) => void }) {
  const [src, setSrc] = useState("");
  const ref = useRef(onError);
  ref.current = onError;
  useEffect(() => {
    let on = true;
    call<string>("image", { project_id: project, path, side }).then((s) => on && setSrc(s), (e) => on && ref.current?.(e));
    return () => { on = false; };
  }, [project, path, side]);
  return src ? <img src={src} alt={base(path)} /> : null;
}

function ImageViewer({ project, path, onClose, onError }: { project: string; path: string; onClose: () => void; onError: (e: unknown) => void }) {
  useBack(true, onClose);
  return (
    <div className="viewer" role="dialog" aria-modal="true" aria-label={path}>
      <header>
        <button className="icon" aria-label="Voltar" onClick={onClose}><ArrowLeft /></button>
        <strong title={path}>{base(path)}</strong>
      </header>
      <div className="picture"><Picture project={project} path={path} side={2400} onError={(e) => { onError(e); onClose(); }} /></div>
    </div>
  );
}

/** Abre um arquivo a partir da conversa, na mesma tela de leitura do explorador. */
export function OpenFile(p: { project: Project; path: string; reload: () => Promise<void>; onError: (e: unknown) => void; onClose: () => void }) {
  return isImage(p.path) ? <ImageViewer {...p} project={p.project.id} /> : <OpenText {...p} />;
}
function OpenText({ project, path, reload, onError, onClose }: { project: Project; path: string; reload: () => Promise<void>; onError: (e: unknown) => void; onClose: () => void }) {
  const [file, setFile] = useState<Opened>();
  const ref = useRef({ onClose, onError });
  ref.current = { onClose, onError };
  useEffect(() => {
    call<string>("file_read", { project_id: project.id, path })
      .then((text) => setFile({ path, text, saved: text }))
      .catch((e) => { ref.current.onError(e); ref.current.onClose(); });
  }, [project.id, path]);
  if (!file) return null;
  return (
    <Viewer key={path} file={file} onClose={onClose}
      onSave={(text) => call("file_write", { project_id: project.id, path, content: text }).then(reload).then(() => setFile({ ...file, saved: text })).catch(onError)} />
  );
}

export default function Files({ project, data, reload, onError, onPreview }: Props) {
  const [at, setAt] = useState("");
  const [file, setFile] = useState<Opened>();
  const [picture, setPicture] = useState("");
  const [menu, setMenu] = useState("");
  const [ask, setAsk] = useState<Dialog>();
  const [del, setDel] = useState<{ path: string; dir: boolean }>();
  // A pasta aberta pode ter sido movida ou excluída por fora.
  const dir = data.dirs.includes(at) ? at : "";

  const api = (cmd: string, args: object) => call(cmd, { project_id: project.id, ...args }).then(reload);
  const here = <T,>(list: T[], path: (x: T) => string) => list.filter((x) => parent(path(x)) === dir);
  const show = (path: string) => isImage(path) ? setPicture(path) :
    call<string>("file_read", { project_id: project.id, path }).then((text) => setFile({ path, text, saved: text })).catch(onError);

  async function importar() {
    const got = await open({ multiple: true });
    for (const f of [got ?? []].flat()) await call("file_import", { project_id: project.id, path: join(dir, pickedName(f)), base64: toB64(await readFile(f)) });
    await reload();
  }

  const more = (path: string, isDir: boolean) => (
    <>
      <button className="icon quiet" aria-label={`Opções de ${base(path)}`} aria-expanded={menu === path} onClick={() => setMenu(menu === path ? "" : path)}><EllipsisVertical /></button>
      {menu === path && (
        <div className="file-menu">
          {!isDir && (
            <button aria-pressed={data.base_files.includes(path)} onClick={() => { setMenu(""); api("file_base", { path, on: !data.base_files.includes(path) }).catch(onError); }}>
              <Pin /> {data.base_files.includes(path) ? "Desafixar" : "Fixar"}
            </button>
          )}
          {/\.html?$/i.test(path) && !isDir && <button onClick={() => { setMenu(""); show(path); }}>Ver código</button>}
          <button onClick={() => { setMenu(""); setAsk({ title: "Novo nome", value: base(path), yes: "Renomear", run: (v) => api("file_move", { from: path, to: join(parent(path), v) }) }); }}>Renomear</button>
          <button onClick={() => {
            setMenu("");
            const options = ["", ...data.dirs.filter((d) => d !== path && !d.startsWith(path + "/"))];
            setAsk({ title: `Mover "${base(path)}" para`, value: parent(path), options, yes: "Mover", run: (v) => (v === parent(path) ? Promise.resolve() : api("file_move", { from: path, to: join(v, base(path)) })) });
          }}>Mover</button>
          <button className="danger" onClick={() => { setMenu(""); setDel({ path, dir: isDir }); }}>Excluir</button>
        </div>
      )}
    </>
  );

  const crumbs = dir ? dir.split("/") : [];
  const folders = here(data.dirs, (d) => d);
  const files = here(data.files, (f) => f.path);
  return (
    <>
      {picture && <ImageViewer project={project.id} path={picture} onClose={() => setPicture("")} onError={onError} />}
      <div className="file-tools">
        <button onClick={() => setAsk({ title: "Nome da pasta", value: "", yes: "Criar pasta", run: (v) => api("file_mkdir", { path: join(dir, v) }) })}><FolderPlus /> Pasta</button>
        <button onClick={() => setAsk({ title: "Nome do arquivo", value: "novo.md", yes: "Criar arquivo", run: (v) => api("file_create", { path: join(dir, v) }).then(() => show(join(dir, v))) })}><FilePlus /> Arquivo</button>
        <button onClick={() => importar().catch(onError)}><FileUp /> Importar</button>
        <button onClick={() => saveZip(project).catch(onError)}><Download /> Zip</button>
      </div>
      <nav className="crumbs" aria-label="Pasta atual">
        <button onClick={() => setAt("")} aria-current={!dir}>{project.name}</button>
        {crumbs.map((c, i) => <button key={i} aria-current={i === crumbs.length - 1} onClick={() => setAt(crumbs.slice(0, i + 1).join("/"))}>{c}</button>)}
      </nav>
      <ul className="plain">
        {folders.map((d) => (
          <li key={d} className="file">
            <button className="row" onClick={() => setAt(d)}><Folder /> <span>{base(d)}</span></button>
            {more(d, true)}
          </li>
        ))}
        {files.map((f) => (
          <li key={f.path} className="file">
            <button className="row" onClick={() => (/\.html?$/i.test(f.path) ? onPreview(f.path) : show(f.path))}>
              <File /> <span>{base(f.path)}</span>
              {data.base_files.includes(f.path) && <Pin className="pinned" aria-label="Fixado" />}
              <small>{size(f.size)}</small>
            </button>
            {more(f.path, false)}
          </li>
        ))}
      </ul>
      {!folders.length && !files.length && <div className="empty-note"><Folder /><b>{dir ? "Pasta vazia" : "Nenhum arquivo ainda"}</b>{!dir && <span>Peça um para a Emma, crie ou importe.</span>}</div>}
      {data.base_files.length > 0 && <p className="dim">A Emma consulta os arquivos fixados em toda tarefa.</p>}
      <p className="dim path trunc" title={data.folder}>{data.folder}</p>
      {filesHidden() && <ShowFolder />}

      {file && (
        <Viewer key={file.path} file={file} onClose={() => setFile(undefined)}
          onSave={(text) => api("file_write", { path: file.path, content: text }).then(() => setFile({ ...file, text, saved: text })).catch(onError)} />
      )}
      {ask && <Prompt {...ask} onNo={() => setAsk(undefined)} onYes={(v) => { const { run } = ask; setAsk(undefined); run(v).catch(onError); }} />}
      {del && (
        <Confirm text={`Excluir ${del.dir ? "a pasta" : "o arquivo"} "${del.path}"${del.dir ? " e tudo dentro dela" : ""}? Uma cópia fica em .lumna/lixeira, na pasta do projeto.`}
          yes="Excluir" onNo={() => setDel(undefined)} onYes={() => { setDel(undefined); api("file_delete", { path: del.path }).catch(onError); }} />
      )}
    </>
  );
}

export function ShowFolder() {
  return (
    <div className="note">
      <p>Seus projetos ainda estão escondidos dentro do app. Libere o acesso e eles vão para Documentos/Lumna, onde qualquer explorador abre e onde continuam se você reinstalar.</p>
      <button className="primary" onClick={askFiles}>Liberar acesso</button>
    </div>
  );
}
