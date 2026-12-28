import { Copy, GitBranch, GitCommitHorizontal } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { call, Project } from "./api";
import { when } from "./Pages";
import { Prompt } from "./ui";

type Commit = { id: string; title: string; body: string; author: string; at: number };
type State = { branch: string; commits: Commit[]; dirty: string[] } | null;
type Change = { path: string; status: string; added: number; removed: number; lines: [string, string][]; cut: boolean };

/** Versões do projeto e o que mudou em cada uma. `pick` abre um commit vindo da conversa. */
export default function Git({ project, version, pick, onPick, onOpen, onError }: { project: Project; version: unknown; pick?: string; onPick: (id?: string) => void; onOpen: (path: string) => void; onError: (e: unknown) => void }) {
  const [state, setState] = useState<State>();
  const [diff, setDiff] = useState<Change[]>();
  const [naming, setNaming] = useState(false);
  const load = useCallback(() => call<State>("git_state", { project_id: project.id }).then(setState, onError), [project.id, onError]);
  useEffect(() => { load(); }, [load, version]);
  useEffect(() => {
    setDiff(undefined);
    if (pick === undefined) return;
    let live = true;
    call<Change[]>("git_diff", { project_id: project.id, id: pick }).then((d) => live && setDiff(d), onError);
    return () => { live = false; };
  }, [pick, project.id, onError, version]);

  if (state === undefined) return <p className="dim" role="status">Lendo as versões</p>;
  if (state === null)
    return (
      <div className="stack">
        <p className="dim">Aqui aparece o que mudou em cada versão. Começa sozinho no seu primeiro pedido no Code, ou agora:</p>
        <button onClick={() => call("git_start", { project_id: project.id }).then(load, onError)}><GitBranch /> Guardar versões</button>
      </div>
    );
  const files = pick !== undefined && (diff ? (
    <div className="diffs">
      {diff.map((c) => (
        <details key={c.path} className="diff" open={diff.length < 6}>
          <summary><span className="path">{c.path}</span> <small>{c.status}</small> <span className="plus">+{c.added}</span> <span className="minus">-{c.removed}</span></summary>
          <div className="code-lines">
            {c.lines.map(([o, t], i) => <div key={i} data-o={o}>{o === "@" ? t : `${o} ${t}`}</div>)}
            {!c.lines.length && <div>Arquivo sem texto para comparar</div>}
          </div>
          {c.cut && <p className="dim">Mudança grande demais para mostrar inteira.</p>}
          {c.status !== "saiu" && <button className="quiet" onClick={() => onOpen(c.path)}>Abrir e editar</button>}
        </details>
      ))}
      {!diff.length && <p className="dim">Nada mudou.</p>}
    </div>
  ) : <p className="dim" role="status">Comparando</p>);
  return (
    <>
      <p className="branch"><GitBranch /> {state.branch}</p>
      <ul className="plain commits">
        {state.dirty.length > 0 && (
          <li>
            <div className="commit">
              <button className="row" aria-expanded={pick === ""} onClick={() => onPick(pick === "" ? undefined : "")}><GitCommitHorizontal /><span className="grow"><b>Ainda sem commit</b><small>{state.dirty.length === 1 ? "1 arquivo mudou" : `${state.dirty.length} arquivos mudaram`}</small></span></button>
              <button onClick={() => setNaming(true)}>Fazer commit</button>
            </div>
            {pick === "" && files}
          </li>
        )}
        {state.commits.map((c) => (
          <li key={c.id}>
            <div className="commit">
              <button className="row" aria-expanded={pick === c.id} onClick={() => onPick(pick === c.id ? undefined : c.id)}><GitCommitHorizontal /><span className="grow"><b>{c.title}</b><small>{c.id.slice(0, 7)}, {c.author}, {when(c.at * 1000)}</small></span></button>
              <button className="icon quiet" aria-label={`Copiar código do commit ${c.id.slice(0, 7)}`} title="Copiar código" onClick={() => navigator.clipboard.writeText(c.id).catch(onError)}><Copy /></button>
            </div>
            {pick === c.id && <>{c.body && <p className="commit-body">{c.body}</p>}{files}</>}
          </li>
        ))}
      </ul>
      {!state.commits.length && !state.dirty.length && <p className="dim">Nenhuma versão ainda.</p>}
      {naming && <Prompt title="O que mudou" value="" yes="Fazer commit" onNo={() => setNaming(false)} onYes={(title) => { setNaming(false); call("git_commit", { project_id: project.id, title }).then(() => { onPick(undefined); return load(); }).catch(onError); }} />}
    </>
  );
}
