import { ArrowDownToLine, ArrowUpFromLine, Copy, GitBranch, GitCommitHorizontal, Link2, RefreshCw, Unlink } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { call, Project } from "./api";
import { when } from "./Pages";
import { Field, Prompt } from "./ui";

type Commit = { id: string; title: string; body: string; author: string; at: number };
type Remote = { name: string; url: string; branch: string; upstream: string | null; ahead: number; behind: number; username: string; has_token?: boolean };
type State = { branch: string; commits: Commit[]; dirty: string[]; remote: Remote | null } | null;
type Change = { path: string; status: string; added: number; removed: number; lines: [string, string][]; cut: boolean };


/** Repositório remoto: conectar, buscar, puxar e enviar sem sair do aparelho. */
function RemoteCard({ project, remote, onDone, onError }: { project: Project; remote: Remote | null; onDone: () => Promise<void>; onError: (e: unknown) => void }) {
  const [open, setOpen] = useState(false);
  const [url, setUrl] = useState(remote?.url ?? "");
  const [branch, setBranch] = useState("");
  const [username, setUsername] = useState(remote?.username ?? "");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState("");
  const [note, setNote] = useState("");

  useEffect(() => {
    setUrl(remote?.url ?? "");
    setUsername(remote?.username ?? "");
  }, [remote?.url, remote?.username]);

  async function run(cmd: string, label: string, args: object = {}) {
    setBusy(cmd);
    setNote("");
    try {
      await call(cmd, { project_id: project.id, username, token, ...args });
      setToken("");
      setNote(label);
      await onDone();
    } catch (e) {
      onError(e);
    } finally {
      setBusy("");
    }
  }

  if (!remote && !open)
    return (
      <div className="stack">
        <p className="dim">Conecte um repositório para baixar e enviar o projeto daqui, sem depender do computador.</p>
        <button onClick={() => setOpen(true)}><Link2 /> Conectar repositório</button>
      </div>
    );

  return (
    <section className="stack" aria-label="Repositório remoto">
      {remote && (
        <p className="dim path">
          {remote.url}
          {remote.upstream ? <> · {remote.ahead} para enviar · {remote.behind} para baixar</> : <> · ramo ainda sem par no remoto</>}
          {remote.has_token ? <> · token guardado no cofre</> : null}
        </p>
      )}
      {remote && !open && (
        <div className="inline wrap">
          <button disabled={!!busy} onClick={() => run("git_fetch", "Busquei o estado do remoto.")}><RefreshCw /> Buscar</button>
          <button disabled={!!busy} onClick={() => run("git_pull", "Puxei o remoto para esta pasta.")}><ArrowDownToLine /> Puxar</button>
          <button className="primary" disabled={!!busy} onClick={() => run("git_push", "Enviei os commits para o remoto.")}><ArrowUpFromLine /> Enviar</button>
          <button className="quiet" disabled={!!busy} onClick={() => setOpen(true)}>Trocar acesso</button>
        </div>
      )}
      {(open || !remote) && (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault();
            run("git_connect", "Repositório conectado e buscado.", { url, branch }).then(() => setOpen(false));
          }}
        >
          <Field label="Endereço HTTPS" hint="Exemplo: https://github.com/voce/projeto.git">
            <input value={url} onChange={(e) => setUrl(e.target.value)} inputMode="url" autoCapitalize="none" autoCorrect="off" required />
          </Field>
          <Field label="Ramo" hint="Vazio usa o ramo atual do projeto.">
            <input value={branch} onChange={(e) => setBranch(e.target.value)} autoCapitalize="none" autoCorrect="off" placeholder="main" />
          </Field>
          <Field label="Usuário" hint="No GitHub pode deixar vazio.">
            <input value={username} onChange={(e) => setUsername(e.target.value)} autoCapitalize="none" autoCorrect="off" />
          </Field>
          <Field label="Token de acesso" hint={remote?.has_token ? "Já tem um guardado no cofre. Cole outro só para trocar." : "Fica no cofre do aparelho, nunca dentro da pasta do projeto."}>
            <input type="password" value={token} onChange={(e) => setToken(e.target.value)} autoCapitalize="none" autoCorrect="off" autoComplete="off" />
          </Field>
          <div className="buttons start">
            <button className="primary" disabled={!!busy || !url.trim()}><Link2 /> {busy === "git_connect" ? "Conectando" : "Conectar e buscar"}</button>
            {remote && <button type="button" className="quiet" disabled={!!busy} onClick={() => run("git_disconnect", "Desconectei do remoto. Os arquivos ficaram.").then(() => setOpen(false))}><Unlink /> Desconectar</button>}
            {remote && <button type="button" onClick={() => setOpen(false)}>Cancelar</button>}
          </div>
        </form>
      )}
      {busy && <p className="dim" role="status">Falando com o remoto…</p>}
      {note && <p className="form-ok" role="status">{note}</p>}
    </section>
  );
}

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
        <RemoteCard project={project} remote={null} onDone={load} onError={onError} />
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
      <RemoteCard project={project} remote={state.remote} onDone={load} onError={onError} />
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
