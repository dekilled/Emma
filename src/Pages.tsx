import { AppWindow, ArrowLeft, Cable, Check, ChevronLeft, ChevronRight, Code, EllipsisVertical, File, FileText, Folder, Image, Images, LayoutGrid, Lightbulb, Lock, MessageCircle, Palette, Pencil, Play, Plus, Puzzle, Search, Settings as Gear } from "lucide-react";
import { ReactNode, useEffect, useRef, useState } from "react";
import { call, LibraryItem, Plugin, Project } from "./api";
import { usePlugins } from "./Plugins";
import { Picture } from "./Files";
import { Look, Wallpaper } from "./look";

export type PageName = "central" | "list" | "library" | "settings" | "look" | "plugins";

export const when = (at: string | number) => {
  const d = new Date(at), days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 864e5);
  const time = d.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  return days <= 0 ? `hoje, ${time}` : days === 1 ? `ontem, ${time}` : d.toLocaleDateString("pt-BR");
};

export function Page({ title, onBack, onCentral, action, nav, children }: { title: string; onBack: () => void; onCentral?: () => void; action?: ReactNode; nav: ReactNode; children: ReactNode }) {
  return (
    <>
      <header className="top">
        <button className="icon" aria-label="Voltar" onClick={onBack}><ArrowLeft /></button>
        <h1>{title}</h1>
        {action}
        {onCentral && <button className="icon" aria-label="Central" title="Central" onClick={onCentral}><LayoutGrid /></button>}
      </header>
      <div className="page-body"><div className="page-in">{children}</div></div>
      <footer className="page-nav">{nav}</footer>
    </>
  );
}

type CentralCard = {
  id: string; name: string; icon: ReactNode; small?: string;
  /** Plug-ins (a porta) e Conectores nunca apagam: um é a oficina, o outro ainda não existe. */
  locked?: boolean; off?: boolean; go?: () => void; toggle?: (on: boolean) => void;
};

/** A Central é a dashboard: funcionalidades e plug-ins no mesmo tabuleiro.
 *  Aceso abre; apagado fica visível e esmaecido, e só reacende no modo de edição (o lápis),
 *  onde também se reordena. A ordem e as funcionalidades apagadas moram no aparelho. */
export function Central({ look, last, busy, onGo, onOpenPlugin, onResume, onError, nav }: {
  look: Look; last?: { project: Project; at: string }; busy: boolean;
  onGo: (to: "chat" | "code" | PageName) => void; onOpenPlugin: (p: Plugin) => void;
  onResume: () => void; onError: (e: unknown) => void; nav: ReactNode;
}) {
  const { plugins, reload } = usePlugins(onError);
  const [editing, setEditing] = useState(false);
  const [order, setOrder] = useState<string[]>(() => {
    try { return JSON.parse(localStorage.getItem("central-order") ?? "[]"); } catch { return []; }
  });
  const [offFeatures, setOffFeatures] = useState<string[]>(() => {
    try { return JSON.parse(localStorage.getItem("central-off") ?? "[]"); } catch { return []; }
  });
  const saveOrder = (next: string[]) => { setOrder(next); localStorage.setItem("central-order", JSON.stringify(next)); };
  const saveOff = (next: string[]) => { setOffFeatures(next); localStorage.setItem("central-off", JSON.stringify(next)); };

  const feature = (id: string, name: string, Icon: typeof MessageCircle, to: "chat" | "code" | PageName): CentralCard => ({
    id, name, icon: <Icon />, off: offFeatures.includes(id), go: () => onGo(to),
    toggle: (on) => saveOff(on ? offFeatures.filter((x) => x !== id) : [...offFeatures, id]),
  });
  const cards: CentralCard[] = [
    feature("chat", "Chat", MessageCircle, "chat"),
    feature("list", "Projetos", Folder, "list"),
    feature("code", "Code", Code, "code"),
    feature("library", "Biblioteca", Images, "library"),
    feature("settings", "Configurações", Gear, "settings"),
    feature("look", "Personalização", Palette, "look"),
    { id: "plugins", name: "Plug-ins", icon: <Puzzle />, locked: true, go: () => onGo("plugins") },
    ...(plugins ?? []).map((p): CentralCard => ({
      id: `plugin:${p.manifest.id}`, name: p.manifest.name,
      icon: <span className="plugin-icon" aria-hidden>{p.manifest.icon}</span>,
      small: p.manifest.description, off: !p.enabled, go: () => onOpenPlugin(p),
      toggle: (on) => { call("plugin_set_enabled", { id: p.manifest.id, enabled: on }).then(reload, onError); },
    })),
    { id: "connectors", name: "Conectores", icon: <Cable />, small: "ainda não existe", locked: true, off: true },
  ];
  const rank = (id: string) => { const i = order.indexOf(id); return i < 0 ? order.length + cards.findIndex((c) => c.id === id) : i; };
  const shown = [...cards].sort((a, b) => rank(a.id) - rank(b.id));
  const move = (id: string, by: number) => {
    const ids = shown.map((c) => c.id);
    const i = ids.indexOf(id), j = i + by;
    if (j < 0 || j >= ids.length) return;
    [ids[i], ids[j]] = [ids[j], ids[i]];
    saveOrder(ids);
  };

  return (
    <>
      <div className="page-body">
        <div className="banner">
          <Wallpaper look={look} kind={look.wall === "liso" ? "montanhas" : look.wall} />
          <h1>Central</h1>
          <button className="icon banner-edit" aria-label={editing ? "Terminar de editar a Central" : "Editar a Central: reordenar, acender e apagar"}
            aria-pressed={editing} title={editing ? "Pronto" : "Editar"} onClick={() => setEditing(!editing)}>
            {editing ? <Check /> : <Pencil />}
          </button>
        </div>
        <div className="page-in">
          {editing && <p className="dim central-hint">Use as setas para reordenar e a lâmpada para acender ou apagar. Plug-ins fica sempre aceso: é a porta de criar, editar e apagar plug-ins.</p>}
          <div className="cards" data-editing={editing}>
            {shown.map((c) => (
              <div key={c.id} className="central-card" data-off={!!c.off}>
                <button className="central-open" aria-disabled={!editing && !!c.off}
                  onClick={() => { if (!editing && !c.off) c.go?.(); }}>
                  {c.icon}
                  <span className="grow"><b>{c.name}</b>{c.small && <small>{c.small}</small>}</span>
                </button>
                {editing && (
                  <span className="central-tools">
                    <button className="icon" aria-label={`Mover ${c.name} para trás`} onClick={() => move(c.id, -1)}><ChevronLeft /></button>
                    {!c.locked && (
                      <button className="icon" aria-pressed={!c.off} aria-label={`${c.off ? "Acender" : "Apagar"} ${c.name}`}
                        title={c.off ? "Acender" : "Apagar"} onClick={() => c.toggle?.(!!c.off)}>
                        <Lightbulb />
                      </button>
                    )}
                    <button className="icon" aria-label={`Mover ${c.name} para frente`} onClick={() => move(c.id, 1)}><ChevronRight /></button>
                  </span>
                )}
              </div>
            ))}
          </div>
          {last && (
            <section className="stack">
              <h2>Retomar</h2>
              <button className="card resume" onClick={onResume}>
                {last.project.kind === "chat" ? <MessageCircle /> : last.project.kind === "code" ? <Code /> : <Folder />}
                <span className="grow"><b>{last.project.name}</b><small>{busy ? "A Emma está trabalhando" : `${last.project.kind === "chat" ? "Conversa" : last.project.kind === "code" ? "Projeto do Code" : "Projeto"}, última atividade ${when(last.at)}`}</small></span>
              </button>
            </section>
          )}
        </div>
      </div>
      <footer className="page-nav">{nav}</footer>
    </>
  );
}

function useLibrary(onError: (e: unknown) => void) {
  const [items, setItems] = useState<LibraryItem[]>();
  useEffect(() => { call<LibraryItem[]>("library").then(setItems, onError); }, [onError]);
  return items;
}

type ListProps = { code: boolean; onMenu: (p: Project) => void; projects: Project[]; activity: Record<string, string>; working: Set<string>; onOpen: (p: Project) => void; onRun: (p: Project, path: string) => void; onNew: () => void; onLink: () => void; onError: (e: unknown) => void };

export function ProjectList({ code, onMenu, projects, activity, working, onOpen, onRun, onNew, onLink, onError }: ListProps) {
  const [q, setQ] = useState("");
  const [root, setRoot] = useState("");
  useEffect(() => { call<{ root: string }>("workspaces").then((w) => setRoot(w.root), onError); }, [onError, projects]);
  const apps = useLibrary(onError)?.filter((i) => i.kind === "app") ?? [];
  if (!projects.length)
    return (
      <div className="empty">
        <span className="moon big" aria-hidden />
        <p>{code ? "Nenhum projeto no Code ainda. Crie um aqui, ou abra os três pontinhos de um projeto em Projetos e toque em “Passar para o Code”." : "Nenhum projeto ainda. Crie um aqui, ou peça para a Emma no Chat: “transforma isso em projeto”."}</p>
        <div className="buttons">
          <button className="primary" onClick={onNew}><Plus /> Novo projeto</button>
          <button onClick={onLink}>Usar uma pasta que já existe</button>
        </div>
      </div>
    );
  const shown = projects.filter((p) => p.name.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <>
      <label className="search"><Search /><input value={q} placeholder="Buscar projeto" aria-label="Buscar projeto" onChange={(e) => setQ(e.target.value)} /></label>
      <section className="workspace"><h2>Pasta dos projetos</h2><small className="path">{root}</small></section>
      <ul className="plain tiles">
        {shown.map((p) => {
          const app = apps.find((i) => i.project_id === p.id);
          const on = working.has(p.id);
          return (
            <li key={p.id} className="tile">
              <button className="open" onClick={() => onOpen(p)}>
                {code ? <Code /> : <Folder />}
                <span className="grow"><b>{p.name}{p.closed && <Lock aria-label="Memória fechada" />}</b><small data-on={on}>{on ? code ? "Emma programando" : "Emma coordenando" : app ? "Pronto para executar" : `Atualizado ${when(activity[p.id] ?? p.updated_at)}`}</small>{(!p.folder.startsWith(root) || p.folder.slice(root.length + 1) !== p.name) && <small className="path">{p.folder.startsWith(root) ? p.folder.slice(root.length + 1) : p.folder}</small>}</span>
              </button>
              {app && !on && <button className="icon" aria-label={`Executar ${p.name}`} title="Executar" onClick={() => onRun(p, app.path)}><Play /></button>}
              <button className="icon" aria-label={`Opções de ${p.name}`} title="Opções" onClick={() => onMenu(p)}><EllipsisVertical /></button>
            </li>
          );
        })}
      </ul>
      {!shown.length && <p className="dim">Nenhum projeto com esse nome.</p>}
    </>
  );
}

/** Miniatura que só é lida do disco quando chega perto da tela. */
function Thumb({ item }: { item: LibraryItem }) {
  const spot = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    const o = new IntersectionObserver((e) => { if (e.some((x) => x.isIntersecting)) { setNear(true); o.disconnect(); } }, { rootMargin: "300px" });
    o.observe(spot.current!);
    return () => o.disconnect();
  }, []);
  return <span ref={spot} className="shot"><Image />{near && <Picture project={item.project_id} path={item.path} side={400} />}</span>;
}

const KINDS = [["", "Todos"], ["app", "Protótipos"], ["texto", "Textos"], ["imagem", "Imagens"], ["arquivo", "Arquivos"]];

export function Library({ projects, onOpen, onError }: { projects: Project[]; onOpen: (p: Project, path: string) => void; onError: (e: unknown) => void }) {
  const [kind, setKind] = useState("");
  const items = useLibrary(onError);
  if (!items) return <p className="dim" role="status">Juntando seus arquivos</p>;
  const shown = items.filter((i) => !kind || i.kind === kind);
  return (
    <>
      <div className="chips" role="radiogroup" aria-label="Tipo">
        {KINDS.map(([k, n]) => <button key={k} role="radio" aria-checked={k === kind} onClick={() => setKind(k)}>{n}</button>)}
      </div>
      <ul className="plain shelf">
        {shown.map((i) => (
          <li key={i.project_id + i.path}>
            <button onClick={() => { const p = projects.find((p) => p.id === i.project_id); if (p) onOpen(p, i.path); }}>
              <span className="thumb" data-kind={i.kind} aria-hidden>{i.excerpt ? i.excerpt.replace(/[#*_`>]/g, "") : i.kind === "imagem" ? <Thumb item={i} /> : i.kind === "app" ? <AppWindow /> : i.kind === "texto" ? <FileText /> : <File />}</span>
              <b>{i.title}</b>
              <small>De: {i.project}</small>
              <small>{when(i.at)}</small>
            </button>
          </li>
        ))}
      </ul>
      {!shown.length && <p className="dim">{kind ? "Nada deste tipo ainda." : "O que a Emma criar para você aparece aqui."}</p>}
    </>
  );
}
