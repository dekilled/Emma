import { FolderPlus, Menu, MessageSquarePlus, PanelRight, Play, Settings as Gear, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { Action, Boot, call, Conversation, filesHidden, ConversationData, keepAlive, onEvent, useDocuments, Project, ProjectData, Task, usd } from "./api";
import Chat from "./Chat";
import { OpenFile } from "./Files";
import Panel from "./Panel";
import Preview from "./Preview";
import { ProjectForm, Settings } from "./Settings";
import { Confirm, useBack } from "./ui";

export type Live = Record<string, { text?: string; activity?: string }>;

export default function App() {
  const [boot, setBoot] = useState<Boot>();
  const [project, setProject] = useState<Project>();
  const [data, setData] = useState<ProjectData>();
  const [conv, setConv] = useState<Conversation>();
  const [chat, setChat] = useState<ConversationData>();
  const [live, setLive] = useState<Live>({});
  const [running, setRunning] = useState<Record<string, Task>>({});
  const [view, setView] = useState<"menu" | "panel" | "settings" | "project" | null>(null);
  const [editing, setEditing] = useState<Project>();
  const [ask, setAsk] = useState<{ text: string; yes: string; run: () => void }>();
  const [preview, setPreview] = useState("");
  const [reading, setReading] = useState("");
  const [error, setError] = useState("");
  const ids = useRef<{ project?: string; conv?: string }>({});
  ids.current = { project: project?.id, conv: conv?.id };

  const fail = useCallback((e: unknown) => setError(String(e)), []);
  useBack(view !== null, () => setView(null));

  const loadBoot = useCallback(async () => {
    const b = await call<Boot>("boot");
    setBoot(b);
    return b;
  }, []);
  const loadProject = useCallback(async (id: string) => {
    const d = await call<ProjectData>("project_open", { id });
    if (ids.current.project === id) setData(d);
    return d;
  }, []);
  const loadChat = useCallback(async (id: string) => {
    const d = await call<ConversationData>("conversation_open", { id });
    if (ids.current.conv === id) setChat(d);
  }, []);

  const openConv = useCallback(
    async (c?: Conversation, keepView = false) => {
      ids.current.conv = c?.id;
      setConv(c);
      setChat(undefined);
      if (!keepView) setView(null);
      if (c) {
        localStorage.setItem("conv", c.id);
        await loadChat(c.id).catch(fail);
      }
    },
    [loadChat, fail],
  );
  const openProject = useCallback(
    async (p: Project, convId?: string | null, keepView = false) => {
      ids.current.project = p.id;
      setProject(p);
      setData(undefined);
      localStorage.setItem("project", p.id);
      const d = await loadProject(p.id);
      await openConv(d.conversations.find((c) => c.id === convId) ?? d.conversations[0], keepView);
    },
    [loadProject, openConv],
  );

  const start = useCallback(
    () =>
      useDocuments()
        .catch(fail)
        .then(loadBoot)
        .then((b) => {
        const last = b.projects.find((p) => p.id === localStorage.getItem("project")) ?? b.projects[0];
        if (last) return openProject(last, localStorage.getItem("conv"));
      })
      .catch(fail),
    [loadBoot, openProject, fail],
  );
  useEffect(() => {
    start();
    let hidden = filesHidden();
    const back = () => {
      if (document.visibilityState !== "visible") return;
      // Voltou das configurações do Android com o acesso liberado.
      if (hidden && !filesHidden()) start();
      hidden = filesHidden();
      // Arquivos podem ter sido mexidos no explorador enquanto o app estava atrás.
      if (ids.current.project) loadProject(ids.current.project).catch(fail);
    };
    document.addEventListener("visibilitychange", back);
    return () => document.removeEventListener("visibilitychange", back);
  }, [start, loadProject, fail]);

  useEffect(() => {
    const off = onEvent((e) => {
      const { project, conv } = ids.current;
      if (e.type === "delta") {
        setLive((l) => ({ ...l, [e.task_id]: { text: (l[e.task_id]?.text ?? "") + e.text } }));
      } else if (e.type === "replace") {
        setLive((l) => ({ ...l, [e.task_id]: { ...l[e.task_id], text: e.text } }));
      } else if (e.type === "activity") {
        setLive((l) => ({ ...l, [e.task_id]: { ...l[e.task_id], activity: e.text } }));
      } else if (e.type === "action") {
        const add = (a: Action) => setChat((c) => (c && c.tasks.some((t) => t.id === a.task_id) ? { ...c, actions: [...c.actions, a] } : c));
        add(e.action);
      } else if (e.type === "memory") {
        if (e.project_id === project) loadProject(project).catch(fail);
      } else {
        const t = e.task;
        setChat((c) => c && { ...c, tasks: c.tasks.map((x) => (x.id === t.id ? t : x)) });
        setRunning((r) => {
          const n = { ...r };
          if (t.status === "running") n[t.id] = t;
          else delete n[t.id];
          return n;
        });
        if (t.status === "running" && t.parent_id && t.conversation_id === conv) loadChat(conv).catch(fail);
        if (t.status !== "running") {
          const done = () => setLive(({ [t.id]: _, ...rest }) => rest);
          if (t.conversation_id === conv) loadChat(conv).then(done, fail);
          else done();
          if (t.project_id === project) loadProject(project).catch(fail);
        }
      }
    });
    return () => void off.then((f) => f());
  }, [loadChat, loadProject, fail]);

  const busy = Object.keys(running).length;
  useEffect(() => keepAlive(busy > 0), [busy > 0]);

  async function newConv(): Promise<Conversation> {
    const c = await call<Conversation>("conversation_create", { project_id: project!.id, profile_id: conv?.profile_id });
    await loadProject(project!.id);
    await openConv(c);
    return c;
  }

  async function send(text: string, profile_id: string) {
    const c = conv ?? (await newConv());
    const t = await call<Task>("send", { conversation_id: c.id, text, profile_id });
    setRunning((r) => ({ ...r, [t.id]: t }));
    // A tarefa pode terminar antes desta resposta chegar; recarregar traz o estado real.
    await Promise.all([loadChat(c.id), loadProject(project!.id)]);
    setConv({ ...c, profile_id, title: c.title || text.slice(0, 48) });
    const now = await call<ConversationData>("conversation_open", { id: c.id });
    if (now.tasks.find((x) => x.id === t.id)?.status !== "running") {
      setRunning(({ [t.id]: _, ...rest }) => rest);
      if (ids.current.conv === c.id) setChat(now);
    }
  }

  async function resume(t: Task, extra_usd: number) {
    await call("task_resume", { id: t.id, extra_usd });
  }

  function removeConv(c: Conversation) {
    setAsk({
      text: `Tirar a conversa "${c.title || "Nova conversa"}" da lista? Arquivos e memória do projeto ficam.`,
      yes: "Tirar conversa",
      run: async () => {
        await call("conversation_delete", { id: c.id });
        const d = await loadProject(project!.id);
        if (conv?.id === c.id) await openConv(d.conversations[0]);
      },
    });
  }
  function removeProject(p: Project) {
    setAsk({
      text: `Tirar o projeto "${p.name}" da lista? A pasta continua no aparelho: ${p.folder}`,
      yes: "Tirar projeto",
      run: async () => {
        await call("project_delete", { id: p.id });
        setView(null);
        const b = await loadBoot();
        if (b.projects[0]) await openProject(b.projects[0]);
        else {
          setProject(undefined);
          setData(undefined);
          openConv(undefined);
        }
      },
    });
  }

  // O app do projeto é o index.html mais perto da raiz.
  const site = data?.files.map((f) => f.path).filter((p) => /(^|\/)index\.html$/i.test(p)).sort((a, b) => a.split("/").length - b.split("/").length)[0];

  if (!boot) return <div className="splash">{error || "Abrindo o Lumna"}</div>;

  return (
    <div className="app" data-view={view ?? ""}>
      <aside className="side">
        <div className="brand">
          <span className="moon" aria-hidden />
          <span className="name">Lumna</span>
          <button className="icon only-small" aria-label="Fechar menu" onClick={() => setView(null)}><X /></button>
        </div>
        <div className="side-head">
          <h2>Projetos</h2>
          <button className="icon" aria-label="Novo projeto" title="Novo projeto" onClick={() => { setEditing(undefined); setView("project"); }}>
            <FolderPlus />
          </button>
        </div>
        <nav className="list projects">
          {boot.projects.map((p) => (
            <button key={p.id} className="row" aria-current={p.id === project?.id} onClick={() => openProject(p).catch(fail)}>
              {p.name}
            </button>
          ))}
        </nav>
        {project && (
          <>
            <div className="side-head">
              <h2>Conversas</h2>
              <button className="icon" aria-label="Nova conversa" title="Nova conversa" onClick={() => newConv().catch(fail)}>
                <MessageSquarePlus />
              </button>
            </div>
            <nav className="list grow">
              {data?.conversations.map((c) => (
                <div key={c.id} className="row-wrap">
                  <button className="row" aria-current={c.id === conv?.id} onClick={() => openConv(c)}>
                    {Object.values(running).some((t) => t.conversation_id === c.id) && <span className="phases" role="img" aria-label="Trabalhando" />}
                    {c.title || "Nova conversa"}
                  </button>
                  <button className="icon quiet" aria-label={`Tirar conversa ${c.title}`} onClick={() => removeConv(c)}><Trash2 /></button>
                </div>
              ))}
            </nav>
          </>
        )}
        <footer className="side-foot">
          <span>{data ? `${usd(data.spending.month)} neste mês` : ""}</span>
          <button className="icon" aria-label="Configurações" title="Configurações" onClick={() => setView("settings")}><Gear /></button>
        </footer>
      </aside>

      <main className="main">
        <header className="top">
          <button className="icon only-small" aria-label="Abrir menu" onClick={() => setView("menu")}><Menu /></button>
          <button className="title" disabled={!project} onClick={() => { setEditing(project); setView("project"); }}>
            <strong>{project?.name ?? "Lumna"}</strong>
            <small>{busy > 0 ? (busy === 1 ? "1 tarefa rodando" : `${busy} tarefas rodando`) : conv?.title || "Nova conversa"}</small>
          </button>
          {site && <button className="use" onClick={() => setPreview(site)}><Play /> Abrir app</button>}
          <button className="icon" aria-label="Memória e arquivos" title="Memória e arquivos" onClick={() => setView(view === "panel" ? null : "panel")}><PanelRight /></button>
        </header>
        {error && (
          <div className="alert" role="alert">
            {error}
            <button className="icon" aria-label="Fechar aviso" onClick={() => setError("")}><X /></button>
          </div>
        )}
        {project ? (
          <Chat key={conv?.id ?? "new"} boot={boot} conv={conv} data={chat} live={live} onSend={send} onResume={(t, x) => resume(t, x).catch(fail)}
            onStop={(t) => call("task_stop", { id: t.id }).catch(fail)} onSettings={() => setView("settings")}
            files={data?.files.map((f) => f.path) ?? []} onOpen={(p) => (/\.html?$/i.test(p) ? setPreview(p) : setReading(p))} reload={() => loadBoot().then(() => {})} />
        ) : (
          <div className="empty"><p>Crie um projeto para começar.</p><button className="primary" onClick={() => setView("project")}>Novo projeto</button></div>
        )}
      </main>

      {view === "panel" && project && data && (
        <Panel key={project.id} onPreview={setPreview} projects={boot.projects} onProject={(p) => openProject(p, null, true).catch(fail)} project={project} data={data} reload={() => loadProject(project.id).then(() => {})} onError={fail} onClose={() => setView(null)} onAsk={setAsk} />
      )}
      {view && <div className="scrim" onClick={() => setView(null)} />}
      {view === "settings" && <Settings boot={boot} reload={() => loadBoot().then(() => {})} onClose={() => setView(null)} onAsk={setAsk} />}
      {view === "project" && (
        <ProjectForm project={editing} onClose={() => setView(null)} onDelete={editing && (() => removeProject(editing))}
          onSaved={async (p) => { await loadBoot(); setView(null); if (editing) setProject(p); else await openProject(p); }} />
      )}
      {reading && project && (
        <OpenFile project={project} path={reading} reload={() => loadProject(project.id).then(() => {})} onError={fail} onClose={() => setReading("")} />
      )}
      {preview && project && (
        <Preview project={project} path={preview} onClose={() => setPreview("")} onFix={(t) => send(t, conv?.profile_id ?? boot.profiles[0].id)} />
      )}
      {ask && <Confirm text={ask.text} yes={ask.yes} onNo={() => setAsk(undefined)} onYes={async () => { const r = ask.run; setAsk(undefined); try { await r(); } catch (e) { fail(e); } }} />}
    </div>
  );
}
