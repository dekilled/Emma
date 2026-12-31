import { ArrowLeft, EllipsisVertical, FolderOpen, FolderPlus, History, LayoutGrid, Link2, MessageSquarePlus, PanelRight, Pencil, Search, Settings as Gear, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Action, Boot, call, Conversation, filesHidden, ConversationData, keepAlive, onEvent, useDocuments, Project, ProjectData, Task } from "./api";
import Chat from "./Chat";
import Dots, { Area, WHERE } from "./Dots";
import Files, { OpenFile, toB64 } from "./Files";
import Git from "./Git";
import { Face, loadLook, LookPage, Wallpaper } from "./look";
import { Central, Library, Page, PageName, ProjectList, when } from "./Pages";
import Panel from "./Panel";
import Preview from "./Preview";
import { LinkWorkspace, ProjectForm, ProjectMenu, Section, SECTIONS, Settings } from "./Settings";
import { PluginChecker, PluginScreen, PluginsPage } from "./Plugins";
import type { Plugin } from "./api";
import { Confirm, Prompt, Sheet, useBack } from "./ui";

export type Live = Record<string, { text?: string; activity?: string }>;
type Opened = { project: Project; path: string };
/** Cada projeto mora numa área só: os de Projetos e os do Code não se misturam. */
const KIND = { chat: "chat", projetos: "projeto", code: "code" } as const;
const HOME = { chat: "chat", projeto: "projetos", code: "code" } as const;
/** Onde fica guardado o último aberto de cada tipo. */
const LAST = { chat: "chat", projeto: "project", code: "code" } as const;

export default function App() {
  const [boot, setBoot] = useState<Boot>();
  const [area, setArea] = useState<Area>("chat");
  const [page, setPage] = useState<PageName | null>(null);
  const [section, setSection] = useState<Section>();
  const [look, setLook] = useState(loadLook);
  const [project, setProject] = useState<Project>();
  const [data, setData] = useState<ProjectData>();
  const [conv, setConv] = useState<Conversation>();
  const [chat, setChat] = useState<ConversationData>();
  const [live, setLive] = useState<Live>({});
  const [running, setRunning] = useState<Record<string, Task>>({});
  const [view, setView] = useState<"menu" | "panel" | "project" | "link" | "more" | "tile" | "diff" | null>(null);
  const [tab, setTab] = useState<"chat" | "files" | "diff">("chat");
  const [commit, setCommit] = useState<string>();
  const [editing, setEditing] = useState<Project>();
  const [moved, setMoved] = useState<Project>();
  const [naming, setNaming] = useState<Conversation>();
  const [ask, setAsk] = useState<{ text: string; yes: string; run: () => void }>();
  const [preview, setPreview] = useState<Opened>();
  const [plugin, setPlugin] = useState<Plugin>();
  const [reading, setReading] = useState<Opened>();
  const [error, setError] = useState("");
  const [left, setLeft] = useState<Area>();
  const [query, setQuery] = useState("");
  const [rowMenu, setRowMenu] = useState<string>();
  const ids = useRef<{ project?: string; conv?: string }>({});
  ids.current = { project: project?.id, conv: conv?.id };

  const fail = useCallback((e: unknown) => setError(String(e)), []);
  // Sem projeto aberto, Projetos e Code mostram a lista.
  const shown = page ?? (area !== "chat" && !project ? "list" : null);
  useBack(page !== null, () => setPage(null));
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
        localStorage.setItem(`conv:${c.project_id}`, c.id);
        await loadChat(c.id).catch(fail);
      }
    },
    [loadChat, fail],
  );
  const openProject = useCallback(
    async (p?: Project, keepView = false) => {
      ids.current.project = p?.id;
      setProject(p);
      setData(undefined);
      setCommit(undefined);
      if (!p) return openConv(undefined, keepView);
      localStorage.setItem(LAST[p.kind], p.id);
      const d = await loadProject(p.id);
      const last = localStorage.getItem(`conv:${p.id}`) ?? localStorage.getItem("conv");
      if (ids.current.project === p.id) await openConv(d.conversations.find((c) => c.id === last) ?? d.conversations[0], keepView);
    },
    [loadProject, openConv],
  );
  const last = useCallback((b: Boot, a: Area) => {
    const id = localStorage.getItem(LAST[KIND[a]]);
    return b.projects.find((p) => p.id === id && p.kind === KIND[a]);
  }, []);

  /** O projeto aberto mudou de tipo: a área acompanha, sem perder a conversa. */
  const settle = useCallback((p: Project) => {
    for (const k of Object.values(LAST)) if (localStorage.getItem(k) === p.id) localStorage.removeItem(k);
    localStorage.setItem(LAST[p.kind], p.id);
    localStorage.setItem("area", HOME[p.kind]);
    setProject(p);
    setArea(HOME[p.kind]);
  }, []);

  const start = useCallback(
    () =>
      useDocuments()
        .catch(fail)
        .then(loadBoot)
        .then((b) => {
          // Sem lugar guardado, como depois de reinstalar, abre no primeiro projeto, de qualquer área.
          const first = b.projects.find((p) => p.kind !== "chat");
          const a = (localStorage.getItem("area") as Area | null) ?? (first ? HOME[first.kind] : "chat");
          setArea(a);
          return openProject(last(b, a) ?? (first && HOME[first.kind] === a ? first : undefined), true);
        })
        .catch(fail),
    [loadBoot, openProject, last, fail],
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
      } else if (e.type === "project") {
        // Mudou de lugar: se está aberto, a tela vai junto.
        loadBoot().catch(fail);
        if (e.project.id === project) settle(e.project);
      } else if (e.type === "memory") {
        if (e.project_id === project) loadProject(project).catch(fail);
      } else if (e.type === "task") {
        const t = e.task;
        const open = t.status === "running" || t.status === "queued";
        setChat((c) => c && { ...c, tasks: c.tasks.map((x) => (x.id === t.id ? t : x)) });
        setRunning((r) => {
          const n = { ...r };
          if (open) n[t.id] = t;
          else delete n[t.id];
          return n;
        });
        if (open && t.parent_id && t.conversation_id === conv) loadChat(conv).catch(fail);
        if (!open) {
          const done = () => setLive(({ [t.id]: _, ...rest }) => rest);
          if (t.conversation_id === conv) loadChat(conv).then(done, fail);
          else done();
          if (t.project_id === project) loadProject(project).catch(fail);
        }
      }
    });
    return () => void off.then((f) => f());
  }, [loadBoot, loadChat, loadProject, settle, fail]);

  // Quem arrastou sem querer precisa saber que a conversa não sumiu.
  useEffect(() => {
    if (!left && !moved) return;
    const t = setTimeout(() => { setLeft(undefined); setMoved(undefined); }, 12_000);
    return () => clearTimeout(t);
  }, [left, moved]);

  const works = Object.values(running);
  const busy = works.length;
  const working = useMemo(() => new Set(Object.values(running).map((t) => t.project_id)), [running]);
  useEffect(() => keepAlive(busy > 0), [busy > 0]);

  /** Troca de área e volta ao último lugar dela. Repetir a área mostra a lista. */
  const go = useCallback(
    (a: Area) => {
      if (!boot) return;
      setView(null);
      if (a === area && !page && a !== "chat") return setPage("list");
      setMoved(undefined);
      setLeft(a !== area && chat?.messages.length ? area : undefined);
      setArea(a);
      setPage(null);
      setTab("chat");
      localStorage.setItem("area", a);
      if (!project || project.kind !== KIND[a]) openProject(last(boot, a)).catch(fail);
    },
    [boot, area, page, project, chat, openProject, last, fail],
  );
  /** Abre um projeto ou uma conversa solta, na área certa. */
  const enter = useCallback(
    (p: Project) => {
      setLeft(undefined);
      setMoved(undefined);
      setArea(HOME[p.kind]);
      localStorage.setItem("area", HOME[p.kind]);
      setPage(null);
      setTab("chat");
      openProject(p).catch(fail);
    },
    [openProject, fail],
  );
  const show = (p: Project, path: string) => (/\.html?$/i.test(path) ? setPreview({ project: p, path }) : setReading({ project: p, path }));

  async function newConv(): Promise<Conversation> {
    const c = await call<Conversation>("conversation_create", { project_id: project!.id, profile_id: conv?.profile_id });
    await loadProject(project!.id);
    await openConv(c);
    return c;
  }
  const fresh = () => (area === "chat" ? openProject(undefined) : newConv().then(() => {})).catch(fail);

  async function send(text: string, profile_id: string, files: File[] = [], to: Project | null | undefined = project) {
    setLeft(undefined);
    let p = to ?? undefined, c = to && to.id === project?.id ? conv : undefined;
    if (!p) {
      const made = await call<{ project: Project; conversation: Conversation }>("chat_create", { title: text || files[0].name });
      [p, c] = [made.project, made.conversation];
      ids.current = { project: p.id, conv: c.id };
      setProject(p);
      setConv(c);
      localStorage.setItem("chat", p.id);
      await loadBoot();
    } else if (!c) c = await call<Conversation>("conversation_create", { project_id: p.id, profile_id });
    if (!c) return;
    ids.current.conv = c.id;
    const sent: string[] = [];
    for (const f of files) sent.push(await call<string>("attach", { project_id: p.id, name: f.name, base64: toB64(new Uint8Array(await f.arrayBuffer())) }));
    const t = await call<Task>("send", { conversation_id: c.id, text, files: sent, profile_id });
    setRunning((r) => ({ ...r, [t.id]: t }));
    // A tarefa pode terminar antes desta resposta chegar; recarregar traz o estado real.
    await Promise.all([loadChat(c.id), loadProject(p.id)]);
    setConv({ ...c, profile_id, title: c.title || (text || files[0].name).slice(0, 48) });
    const now = await call<ConversationData>("conversation_open", { id: c.id });
    if (now.tasks.find((x) => x.id === t.id)?.status !== "running") {
      setRunning(({ [t.id]: _, ...rest }) => rest);
      if (ids.current.conv === c.id) setChat(now);
    }
  }

  /** Pedido feito fora do Chat, como criar um plug-in: já vai numa conversa nova, sem passar pelo campo de escrever. */
  async function askEmma(text: string) {
    setPlugin(undefined);
    setView(null);
    setPage(null);
    setArea("chat");
    localStorage.setItem("area", "chat");
    await openProject(undefined);
    await send(text, (boot!.profiles.find((p) => p.key === "chat") ?? boot!.profiles[0]).id, [], null);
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
    const solta = p.kind === "chat";
    setAsk({
      text: `Tirar ${solta ? "a conversa" : "o projeto"} "${p.name}" da lista? A pasta continua no aparelho: ${p.folder}`,
      yes: solta ? "Tirar conversa" : "Tirar projeto",
      run: async () => {
        await call("project_delete", { id: p.id });
        setView(null);
        await loadBoot();
        if (project?.id === p.id) await openProject(undefined);
      },
    });
  }
  /** Passa para a outra área. Na lista, ele sai dela e um aviso leva até lá; aberto, a tela vai junto. */
  async function move(p: Project) {
    const inside = !shown && project?.id === p.id;
    const q = await call<Project>("project_move", { id: p.id, kind: p.kind === "code" ? "projeto" : "code" });
    setView(null);
    if (inside) settle(q);
    else {
      if (project?.id === p.id) await openProject(undefined);
      setLeft(undefined);
      setMoved(q);
    }
    await loadBoot();
  }
  /** Abre o projeto para onde o Chat mandou um pedido, na conversa nova. */
  async function toWork(name: string) {
    const b = await loadBoot();
    const p = b.projects.find((p) => p.kind !== "chat" && p.name === name);
    if (!p) return;
    localStorage.removeItem(`conv:${p.id}`);
    localStorage.removeItem("conv");
    enter(p);
  }

  if (!boot) return <div className="splash">{error || "Abrindo o Lumna"}</div>;

  const reload = () => loadBoot().then(() => {});
  const reloadProject = async () => { if (project) await loadProject(project.id); };
  const at = (p: Project) => boot.activity[p.id] ?? p.updated_at;
  const recent = [...boot.projects].sort((a, b) => at(b).localeCompare(at(a)));
  const chats = recent.filter((p) => p.kind === "chat");
  const projects = recent.filter((p) => p.kind === KIND[area]);
  const nav = <Dots area={area} onPick={go} />;
  const back = () => setPage(null);
  const settings = (s?: Section) => { setSection(s); setPage("settings"); };
  const here = works.filter((t) => t.project_id === project?.id && t.parent_id && (area !== "code" || t.conversation_id === conv?.id));
  const queued = here.filter((t) => t.status === "queued").length;
  const doing = here.length - queued;
  const status = [doing && (doing === 1 ? "1 trabalho rodando" : `${doing} trabalhos rodando`), queued && `${queued} na fila`].filter(Boolean).join(", ");
  // O que ela faz agora nesta conversa, para o cabeçalho.
  const mine = works.filter((t) => t.conversation_id === conv?.id && t.status === "running");
  const acting = mine.map((t) => live[t.id]?.activity).filter(Boolean).pop() ?? (mine.length ? (mine.some((t) => live[t.id]?.text) ? "Escrevendo" : "Pensando") : "");
  const quiet = (p: Project) => working.has(p.id) && <span className="phases" role="img" aria-label="Trabalhando" />;

  const talk = (
    <Chat key={`${area === "code"}:${conv?.id ?? "new"}`} boot={boot} conv={conv} data={chat} live={live} onSend={send}
      onResume={(t, x) => call("task_resume", { id: t.id, extra_usd: x }).catch(fail)} onStop={(t) => call("task_stop", { id: t.id }).catch(fail)}
      onSettings={settings} area={area} project={project} info={data} nav={nav} onError={fail} reload={reload}
      onCode={(w) => toWork(w).catch(fail)}
      onCommit={(id) => { setCommit(id); if (area === "code") setTab("diff"); else setView("diff"); }}
      onOpen={(p) => project && show(project, p)} />
  );

  return (
    <div className="app" data-view={view ?? ""} data-area={area} data-page={shown ?? ""}>
      <PluginChecker />
      <Wallpaper look={look} />
      <aside className="side">
        <div className="brand">
          <button className="home" onClick={() => { setView(null); setPage("central"); }}><span className="moon" aria-hidden /><span className="name">Lumna</span></button>
          <button className="icon only-small" aria-label="Fechar menu" onClick={() => setView(null)}><X /></button>
        </div>
        <label className="search side-search">
          <Search />
          <input value={query} placeholder="Buscar conversa" aria-label="Buscar conversa" onChange={(e) => setQuery(e.target.value)} />
        </label>
        {area === "chat" ? (
          <>
            <div className="side-head">
              <h2>Conversas</h2>
              <button className="icon" aria-label="Nova conversa" title="Nova conversa" onClick={() => { back(); fresh(); }}><MessageSquarePlus /></button>
            </div>
            <nav className="list grow">
              {chats.filter((p) => p.name.toLowerCase().includes(query.trim().toLowerCase())).map((p) => (
                <div key={p.id} className="row-wrap">
                  <button className="row" aria-current={p.id === project?.id} onClick={() => enter(p)}>
                    {quiet(p)}
                    <span className="grow"><b>{p.name}</b><small>{when(at(p))}</small></span>
                  </button>
                  {rowMenu === p.id ? (
                    <button className="icon quiet" aria-label={`Tirar conversa ${p.name}`} title="Tirar da lista" onClick={() => { setRowMenu(undefined); removeProject(p); }}><Trash2 /></button>
                  ) : (
                    <button className="icon quiet" aria-label={`Opções de ${p.name}`} aria-expanded={false} onClick={() => setRowMenu(p.id)}><EllipsisVertical /></button>
                  )}
                </div>
              ))}
              {!!query.trim() && !chats.some((p) => p.name.toLowerCase().includes(query.trim().toLowerCase())) && <p className="dim" style={{ padding: "8px 10px" }}>Nenhuma conversa com esse nome.</p>}
            </nav>
          </>
        ) : (
          <>
            <button className="row all" onClick={() => { setView(null); setPage("list"); }}><FolderOpen /> {area === "code" ? "Projetos do Code" : "Todos os projetos"}</button>
            {project && (
              <>
                <div className="side-head">
                  <h2>{project.name}</h2>
                  <button className="icon" aria-label="Nova conversa" title="Nova conversa" onClick={() => { back(); fresh(); }}><MessageSquarePlus /></button>
                </div>
                <nav className="list grow">
                  {data?.conversations.filter((c) => (c.title || "Nova conversa").toLowerCase().includes(query.trim().toLowerCase())).map((c) => (
                    <div key={c.id} className="row-wrap">
                      <button className="row" aria-current={c.id === conv?.id} onClick={() => { back(); openConv(c); }}>
                        {works.some((t) => t.conversation_id === c.id) && <span className="phases" role="img" aria-label="Trabalhando" />}
                        <span className="grow">
                          <b>{c.title || "Nova conversa"}</b>
                          <small>{boot.profiles.find((x) => x.id === c.profile_id)?.name ?? project.name}</small>
                        </span>
                      </button>
                      {rowMenu === c.id ? (
                        <>
                          <button className="icon quiet" aria-label={`Renomear conversa ${c.title}`} title="Renomear" onClick={() => { setRowMenu(undefined); setNaming(c); }}><Pencil /></button>
                          <button className="icon quiet" aria-label={`Tirar conversa ${c.title}`} title="Tirar da lista" onClick={() => { setRowMenu(undefined); removeConv(c); }}><Trash2 /></button>
                        </>
                      ) : (
                        <button className="icon quiet" aria-label={`Opções de ${c.title || "Nova conversa"}`} aria-expanded={false} onClick={() => setRowMenu(c.id)}><EllipsisVertical /></button>
                      )}
                    </div>
                  ))}
                </nav>
              </>
            )}
          </>
        )}
        <div className="side-foot">
          <button onClick={() => { setView(null); setPage("central"); }}><LayoutGrid /> Central</button>
          <button onClick={() => { setView(null); settings(); }}><Gear /> Configurações</button>
        </div>
      </aside>

      <main className="main">
        {error && (
          <div className="alert" role="alert">
            {error}
            <button className="icon" aria-label="Fechar aviso" onClick={() => setError("")}><X /></button>
          </div>
        )}
        {left && !page && (
          <div className="moved" role="status">
            <span>Sua conversa continua <b>{WHERE[left]}</b>.</span>
            <button className="primary" onClick={() => go(left)}>Voltar</button>
            <button className="icon" aria-label="Fechar aviso" onClick={() => setLeft(undefined)}><X /></button>
          </div>
        )}
        {moved && shown === "list" && (
          <div className="moved low" role="status">
            <span><b>{moved.name}</b> agora está {WHERE[HOME[moved.kind]]}.</span>
            <button className="primary" onClick={() => enter(moved)}>Abrir</button>
            <button className="icon" aria-label="Fechar aviso" onClick={() => setMoved(undefined)}><X /></button>
          </div>
        )}
        {shown === "central" && (
          <Central look={look} nav={nav} boot={boot} working={working} works={works} live={live} onPhoto={() => setPage("look")}
            onResume={enter} onError={fail}
            onOpenPlugin={(p) => { setPlugin(p); setPage("plugins"); }}
            onGo={(to) => {
              if (to === "chat") return go(to);
              setMoved(undefined);
              setSection(undefined);
              if (to !== "list" && to !== "code") return setPage(to);
              const a = to === "code" ? "code" : "projetos";
              setArea(a);
              setTab("chat");
              localStorage.setItem("area", a);
              if (project?.kind !== KIND[a]) openProject(last(boot, a)).catch(fail);
              setPage("list");
            }} />
        )}
        {shown === "list" && (
          <Page title={area === "code" ? "Code" : "Projetos"} nav={nav} onBack={() => (project && page ? back() : setPage("central"))} onCentral={() => setPage("central")}
            action={
              <span className="more">
                <button className="icon" aria-label="Opções de projetos" aria-expanded={view === "more"} onClick={() => setView(view === "more" ? null : "more")}><EllipsisVertical /></button>
                {view === "more" && (
                  <span className="pop">
                    <button onClick={() => { setEditing(undefined); setView("project"); }}><FolderPlus /> Novo projeto</button>
                    <button onClick={() => setView("link")}><Link2 /> Usar uma pasta que já existe</button>
                  </span>
                )}
              </span>
            }>
            <ProjectList code={area === "code"} onMenu={(p) => { setEditing(p); setView("tile"); }} projects={projects} activity={boot.activity} working={working} onOpen={enter} onRun={show} onError={fail}
              onNew={() => { setEditing(undefined); setView("project"); }} onLink={() => setView("link")} />
          </Page>
        )}
        {shown === "library" && <Page title="Biblioteca" nav={nav} onBack={() => setPage("central")}><Library projects={boot.projects} onOpen={show} onError={fail} /></Page>}
        {shown === "look" && <Page title="Personalização" nav={nav} onBack={() => setPage("central")}><LookPage look={look} onChange={setLook} /></Page>}
        {shown === "plugins" && !plugin && (
          <Page title="Plug-ins" nav={nav} onBack={() => setPage("central")} onCentral={() => setPage("central")}>
            <PluginsPage onOpen={setPlugin} onError={fail}
              onAskEmma={(idea) => askEmma(`Emma, cria um plug-in pra mim: ${idea}`).catch(fail)} />
          </Page>
        )}
        {shown === "plugins" && plugin && (
          <>
            <header className="top plugin-top">
              <button className="icon" aria-label="Voltar" onClick={() => setPlugin(undefined)}><ArrowLeft /></button>
              <h1>{plugin.manifest.icon} {plugin.manifest.name}</h1>
              <button className="icon" aria-label="Central" title="Central" onClick={() => { setPlugin(undefined); setPage("central"); }}><LayoutGrid /></button>
            </header>
            <PluginScreen key={plugin.manifest.id} plugin={plugin} onFix={(t) => askEmma(t).catch(fail)} />
            <footer className="page-nav">{nav}</footer>
          </>
        )}
        {shown === "settings" && (
          <Page title={SECTIONS.find((s) => s.key === section)?.name ?? "Configurações"} nav={nav} onBack={() => (section ? setSection(undefined) : setPage("central"))} onCentral={() => setPage("central")}>
            <Settings boot={boot} section={section} onSection={setSection} reload={reload} onAsk={setAsk} />
          </Page>
        )}
        {!shown && (
          <>
            <header className="top float">
              <button className="icon" aria-label="Central" title="Central" onClick={() => setPage("central")}><LayoutGrid /></button>
              <button className="title" data-acting={!!acting} disabled={!project || area === "chat"} onClick={() => { setEditing(project); setView("project"); }}>
                <Face look={look} acting={!!acting} />
                <span className="grow">
                  <strong>{project?.name ?? "Nova conversa"}</strong>
                  <small role="status">{acting || status || (area === "chat" ? "Emma" : conv?.title || "Nova conversa")}</small>
                </span>
              </button>
              {project && <button className="icon" aria-label="Nova conversa" title="Nova conversa" onClick={fresh}><MessageSquarePlus /></button>}
              <button className="icon only-small" aria-label="Conversas" title="Conversas" onClick={() => setView("menu")}><History /></button>
              {project && (area !== "chat" || !!data?.files.length) && <button className="icon" aria-label="Memória e arquivos" title="Memória e arquivos" onClick={() => setView(view === "panel" ? null : "panel")}><PanelRight /></button>}
            </header>
            {area !== "code" ? talk : project && (
              <div className="code" data-tab={tab}>
                <div className="tabs" role="tablist" aria-label="Code">
                  {([["chat", "Conversa"], ["files", "Arquivos"], ["diff", "O que mudou"]] as const).map(([k, n]) => <button key={k} role="tab" data-tab={k} aria-selected={tab === k} onClick={() => setTab(k)}>{n}</button>)}
                </div>
                <div className="code-chat">{talk}</div>
                <div className="code-side">
                  {data && (tab === "diff"
                    ? <Git project={project} version={data} pick={commit} onPick={setCommit} onOpen={(p) => setReading({ project, path: p })} onError={fail} />
                    : <Files project={project} data={data} reload={reloadProject} onError={fail} onPreview={(path) => setPreview({ project, path })} />)}
                </div>
                {tab !== "chat" && <footer className="page-nav narrow">{nav}</footer>}
              </div>
            )}
          </>
        )}
      </main>

      {view === "panel" && project && data && (
        <Panel key={project.id} area={area} onPreview={(path) => setPreview({ project, path })} projects={boot.projects.filter((p) => p.kind === project.kind)} onProject={(p) => openProject(p, true).catch(fail)} project={project} data={data} reload={reloadProject} onError={fail} onClose={() => setView(null)} onAsk={setAsk} />
      )}
      {view && <div className="scrim" onClick={() => setView(null)} />}
      {view === "project" && (
        <ProjectForm project={editing} kind={KIND[area]} onMove={editing && (() => move(editing).catch(fail))} onClose={() => setView(null)} onDelete={editing && (() => removeProject(editing))}
          onSaved={async (p) => { await loadBoot(); setView(null); if (!editing) enter(p); else if (p.id === project?.id) setProject(p); }} />
      )}
      {view === "link" && <LinkWorkspace kind={KIND[area]} onClose={() => setView(null)} onSaved={async (p) => { await loadBoot(); setView(null); enter(p); }} />}
      {view === "tile" && editing && (
        <ProjectMenu project={editing} onClose={() => setView(null)} onOpen={() => { setView(null); enter(editing); }} onMove={() => move(editing).catch(fail)}
          onEdit={() => setView("project")} onDelete={() => { setView(null); removeProject(editing); }} />
      )}
      {view === "diff" && project && (
        <Sheet title="O que mudou" onClose={() => setView(null)}>
          <Git project={project} version={data} pick={commit} onPick={setCommit} onOpen={(p) => { setView(null); setReading({ project, path: p }); }} onError={fail} />
        </Sheet>
      )}
      {naming && (
        <Prompt title="Nome da conversa" value={naming.title} yes="Salvar nome" onNo={() => setNaming(undefined)}
          onYes={(title) => {
            const c = naming;
            setNaming(undefined);
            call<Conversation>("conversation_rename", { id: c.id, title }).then((n) => { if (conv?.id === n.id) setConv(n); return reloadProject(); }).catch(fail);
          }} />
      )}
      {reading && (
        <OpenFile project={reading.project} path={reading.path} reload={reloadProject} onError={fail} onClose={() => setReading(undefined)} />
      )}
      {preview && (
        <Preview project={preview.project} path={preview.path} onClose={() => setPreview(undefined)}
          onFix={async (t) => {
            const p = preview.project;
            if (p.id !== project?.id) { setPage(null); setArea(HOME[p.kind]); localStorage.setItem("area", HOME[p.kind]); await openProject(p); }
            await send(t, conv?.profile_id ?? boot.profiles[0].id, [], p);
          }} />
      )}
      {ask && <Confirm text={ask.text} yes={ask.yes} onNo={() => setAsk(undefined)} onYes={async () => { const r = ask.run; setAsk(undefined); try { await r(); } catch (e) { fail(e); } }} />}
    </div>
  );
}
