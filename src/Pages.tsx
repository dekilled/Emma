import { AppWindow, ArrowDown, ArrowLeft, ArrowUp, Cable, Check, Code, EllipsisVertical, Expand, File, FileText, Folder, GripVertical, Image, Images, LayoutGrid, Lock, MessageCircle, Palette, Pencil, Play, Plus, Puzzle, Search, Settings as Gear, X } from "lucide-react";
import { ReactNode, useEffect, useRef, useState } from "react";
import type { Live } from "./App";
import { Boot, call, LibraryItem, Plugin, Project, Task } from "./api";
import { usePlugins } from "./Plugins";
import { Picture } from "./Files";
import { Face, Look, Wallpaper } from "./look";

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
  locked?: boolean; off?: boolean; go?: () => void; toggle?: (on: boolean) => void;
};
type GridMode = "horizontal" | "vertical";
type ResumeSort = "recentes" | "antigos" | "mensagens" | "midia-mais" | "midia-menos" | "artefatos";
const PAGE_SIZE = 6;
const stored = <T,>(key: string, fallback: T): T => { try { return JSON.parse(localStorage.getItem(key) ?? "") as T; } catch { return fallback; } };
const keep = (key: string, value: unknown) => localStorage.setItem(key, JSON.stringify(value));

/** Configuração modular da Central: cada módulo lê/grava só a sua parte, no aparelho. */
function useCentralConfig() {
  const [order, setOrder] = useState<string[]>(() => stored("central-order", []));
  const [offFeatures, setOffFeatures] = useState<string[]>(() => stored("central-off", []));
  const [mode, setModeState] = useState<GridMode>(() => stored("central-grid-mode", "horizontal"));
  const [resumeFilter, setResumeFilterState] = useState<"semana" | "usados">(() => stored("central-resume-filter", "semana"));
  return {
    order, offFeatures, mode, resumeFilter,
    saveOrder: (v: string[]) => { setOrder(v); keep("central-order", v); },
    saveOff: (v: string[]) => { setOffFeatures(v); keep("central-off", v); },
    setMode: (v: GridMode) => { setModeState(v); keep("central-grid-mode", v); },
    setResumeFilter: (v: "semana" | "usados") => { setResumeFilterState(v); keep("central-resume-filter", v); },
  };
}

/** Módulo da grade: páginas com snap, nos dois sentidos. Não empurra o Retomar. */
function AppGrid({ cards, mode }: { cards: CentralCard[]; mode: GridMode }) {
  const pages: CentralCard[][] = [];
  for (let i = 0; i < cards.length; i += PAGE_SIZE) pages.push(cards.slice(i, i + PAGE_SIZE));
  const [page, setPage] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const onScroll = () => {
    const el = box.current; if (!el) return;
    const size = mode === "horizontal" ? el.clientWidth : el.clientHeight;
    const pos = mode === "horizontal" ? el.scrollLeft : el.scrollTop;
    if (size) setPage(Math.min(pages.length - 1, Math.round(pos / size)));
  };
  const goPage = (i: number) => {
    const el = box.current; if (!el) return;
    el.scrollTo(mode === "horizontal" ? { left: i * el.clientWidth, behavior: "smooth" } : { top: i * el.clientHeight, behavior: "smooth" });
  };
  return (
    <section className="grid-module" aria-label="Aplicativos e plug-ins">
      <div ref={box} className="app-grid" data-mode={mode} onScroll={onScroll}>
        {pages.map((items, pi) => (
          <div key={pi} className="grid-page cards">
            {items.map((c) => (
              <div key={c.id} className="central-card" data-off={!!c.off}>
                <button className="central-open" aria-disabled={!!c.off} onClick={() => { if (!c.off) c.go?.(); }}>
                  {c.icon}
                  <span className="grow"><b>{c.name}</b>{c.small && <small>{c.small}</small>}</span>
                </button>
              </div>
            ))}
          </div>
        ))}
      </div>
      {pages.length > 1 && (
        <div className="grid-dots" role="tablist" aria-label="Páginas da grade">
          {pages.map((_, i) => <button key={i} role="tab" aria-selected={i === page} aria-label={`Página ${i + 1} de ${pages.length}`} onClick={() => goPage(i)} />)}
        </div>
      )}
    </section>
  );
}

/** Edição da Central: uma lista em que cada cartão se arrasta pela alça e se liga ou desliga na chave. */
function CardEditor({ cards, mode, onMode, onOrder }: { cards: CentralCard[]; mode: GridMode; onMode: (m: GridMode) => void; onOrder: (ids: string[]) => void }) {
  const [held, setHeld] = useState<string>();
  const list = useRef<HTMLUListElement>(null);
  const ids = useRef<string[]>([]);
  ids.current = cards.map((c) => c.id);
  const place = (id: string, to: number) => {
    const next = ids.current.filter((x) => x !== id);
    next.splice(Math.max(0, Math.min(next.length, to)), 0, id);
    if (next.join() !== ids.current.join()) { ids.current = next; onOrder(next); }
  };
  useEffect(() => {
    if (!held) return;
    const move = (e: PointerEvent) => {
      const el = list.current; if (!el) return;
      const area = el.getBoundingClientRect();
      if (e.clientY > area.bottom - 44) el.scrollTop += 10;
      else if (e.clientY < area.top + 44) el.scrollTop -= 10;
      const rows = [...el.children].map((r) => r.getBoundingClientRect());
      const to = rows.findIndex((r) => e.clientY < r.bottom);
      place(held, to < 0 ? rows.length - 1 : to);
    };
    const drop = () => setHeld(undefined);
    addEventListener("pointermove", move);
    addEventListener("pointerup", drop);
    addEventListener("pointercancel", drop);
    return () => { removeEventListener("pointermove", move); removeEventListener("pointerup", drop); removeEventListener("pointercancel", drop); };
  }, [held]);
  return (
    <section className="card-editor" aria-label="Editar a Central">
      <p className="dim">Arraste pela alça para mudar a ordem. O que você desligar some da Central e volta por aqui.</p>
      <ul ref={list} className="plain">
        {cards.map((c, i) => (
          <li key={c.id} data-off={!!c.off} data-held={held === c.id}>
            <span className="grip" title="Arrastar" onPointerDown={(e) => { e.preventDefault(); if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId); setHeld(c.id); }}><GripVertical /></span>
            {c.icon}
            <b className="grow">{c.name}</b>
            <button className="icon" aria-label={`Subir ${c.name}`} disabled={i === 0} onClick={() => place(c.id, i - 1)}><ArrowUp /></button>
            <button className="icon" aria-label={`Descer ${c.name}`} disabled={i === cards.length - 1} onClick={() => place(c.id, i + 1)}><ArrowDown /></button>
            {c.locked ? <span className="toggle-space"><Lock aria-label="Fica sempre na Central" /></span>
              : <button className="toggle" role="switch" aria-checked={!c.off} aria-label={c.name} title={c.off ? "Ligar" : "Desligar"} onClick={() => c.toggle?.(!!c.off)}><i /></button>}
          </li>
        ))}
      </ul>
      <div className="chips" role="radiogroup" aria-label="Deslize da grade">
        <button role="radio" aria-checked={mode === "horizontal"} onClick={() => onMode("horizontal")}>Deslizar pro lado</button>
        <button role="radio" aria-checked={mode === "vertical"} onClick={() => onMode("vertical")}>Deslizar pra cima</button>
      </div>
    </section>
  );
}

type ResumeItem = { project: Project; at: string; messages: number; media: number; artifacts: number; busy: boolean };
const KIND_NAME = { chat: "Conversa", projeto: "Projeto", code: "Code" } as const;
const KIND_ICON = { chat: MessageCircle, projeto: Folder, code: Code } as const;

function ResumeRow({ item, onOpen }: { item: ResumeItem; onOpen: (p: Project) => void }) {
  const Icon = KIND_ICON[item.project.kind];
  return (
    <button className="card resume" onClick={() => onOpen(item.project)}>
      <Icon />
      <span className="grow">
        <b>{item.project.name}</b>
        <small>{item.busy ? "A Emma está trabalhando" : `${KIND_NAME[item.project.kind]} · ${when(item.at)} · ${item.messages} ${item.messages === 1 ? "mensagem" : "mensagens"}`}</small>
      </span>
    </button>
  );
}

/** Módulo Retomar: rolagem própria, 4 de cara, expandir até o header com filtros. */
function ResumeModule({ items, filter, setFilter, onOpen }: {
  items: ResumeItem[]; filter: "semana" | "usados"; setFilter: (f: "semana" | "usados") => void; onOpen: (p: Project) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const [sort, setSort] = useState<ResumeSort>("recentes");
  const [kind, setKind] = useState<"" | Project["kind"]>("");
  const weekAgo = Date.now() - 7 * 864e5;
  const compact = (filter === "semana"
    ? items.filter((i) => +new Date(i.at) >= weekAgo).sort((a, b) => b.at.localeCompare(a.at))
    : [...items].sort((a, b) => b.messages - a.messages || b.at.localeCompare(a.at))).slice(0, 4);
  const sorted = items.filter((i) => !kind || i.project.kind === kind).sort((a, b) =>
    sort === "antigos" ? a.at.localeCompare(b.at)
    : sort === "mensagens" ? b.messages - a.messages || b.at.localeCompare(a.at)
    : sort === "midia-mais" ? b.media - a.media || b.at.localeCompare(a.at)
    : sort === "midia-menos" ? a.media - b.media || b.at.localeCompare(a.at)
    : sort === "artefatos" ? b.artifacts - a.artifacts || b.at.localeCompare(a.at)
    : b.at.localeCompare(a.at));
  const dayLabel = (at: string) => {
    const d = new Date(at), today = new Date(); today.setHours(0, 0, 0, 0);
    const diff = Math.round((+today - +new Date(d).setHours(0, 0, 0, 0)) / 864e5);
    return diff <= 0 ? "Hoje" : diff === 1 ? "Ontem" : diff < 7 ? "Esta semana" : diff < 31 ? "Este mês" : "Mais antigo";
  };
  const grouped = sort === "recentes" || sort === "antigos";
  let lastDay = "";
  return (
    <section className="resume-module" aria-label="Retomar">
      <div className="resume-head">
        <h2>Retomar</h2>
        <div className="chips" role="radiogroup" aria-label="Filtro do Retomar">
          <button role="radio" aria-checked={filter === "semana"} onClick={() => setFilter("semana")}>Última semana</button>
          <button role="radio" aria-checked={filter === "usados"} onClick={() => setFilter("usados")}>Mais usados</button>
        </div>
        <button className="icon" aria-label="Expandir o Retomar" title="Ver todas" onClick={() => setExpanded(true)}><Expand /></button>
      </div>
      <div className="resume-scroll">
        {compact.map((i) => <ResumeRow key={i.project.id} item={i} onOpen={onOpen} />)}
        {!compact.length && <p className="dim">{filter === "semana" ? "Nada usado na última semana. Expanda para ver tudo." : "Nenhuma conversa ainda."}</p>}
      </div>
      {expanded && (
        <div className="resume-expanded" role="dialog" aria-label="Todas as conversas">
          <div className="resume-head">
            <h2>Retomar</h2>
            <button className="icon" aria-label="Fechar o Retomar expandido" onClick={() => setExpanded(false)}><X /></button>
          </div>
          <div className="filter-line">
            <div className="chips scroll" role="radiogroup" aria-label="Tipo">
              {([["", "Todos"], ["chat", "Conversas"], ["projeto", "Projetos"], ["code", "Code"]] as const).map(([k, n]) => (
                <button key={k} role="radio" aria-checked={kind === k} onClick={() => setKind(k)}>{n}</button>
              ))}
            </div>
            <select className="sort-select" aria-label="Ordenar por" value={sort} onChange={(e) => setSort(e.target.value as ResumeSort)}>
              <option value="recentes">Recentes</option>
              <option value="antigos">Mais antigos</option>
              <option value="mensagens">Mais mensagens</option>
              <option value="midia-mais">Mais mídia</option>
              <option value="midia-menos">Menos mídia</option>
              <option value="artefatos">Mais artefatos</option>
            </select>
          </div>
          <div className="resume-scroll grow">
            {sorted.map((i) => {
              const day = grouped ? dayLabel(i.at) : "";
              const head = day && day !== lastDay ? day : "";
              lastDay = day;
              return (
                <div key={i.project.id} className="resume-entry">
                  {head && <h3 className="section-label">{head}</h3>}
                  <ResumeRow item={i} onOpen={(p) => { setExpanded(false); onOpen(p); }} />
                  {(sort === "midia-mais" || sort === "midia-menos" || sort === "artefatos") && (
                    <small className="dim resume-meta">{i.media} {i.media === 1 ? "mídia" : "mídias"} · {i.artifacts} {i.artifacts === 1 ? "artefato" : "artefatos"}</small>
                  )}
                </div>
              );
            })}
            {!sorted.length && <p className="dim">Nada deste tipo ainda.</p>}
          </div>
        </div>
      )}
    </section>
  );
}

/** A Central modular: banner, grade paginada e Retomar, cada um no seu módulo. */
export function Central({ look, boot, working, works, live, onPhoto, onGo, onOpenPlugin, onResume, onError, nav }: {
  look: Look; boot: Boot; working: Set<string>; works: Task[]; live: Live; onPhoto: () => void;
  onGo: (to: "chat" | "code" | PageName) => void; onOpenPlugin: (p: Plugin) => void;
  onResume: (p: Project) => void; onError: (e: unknown) => void; nav: ReactNode;
}) {
  const { plugins, reload } = usePlugins(onError);
  const cfg = useCentralConfig();
  const [editing, setEditing] = useState(false);
  const library = useLibrary(onError);
  const feature = (id: string, name: string, Icon: typeof MessageCircle, to: "chat" | "code" | PageName): CentralCard => ({
    id, name, icon: <Icon />, off: cfg.offFeatures.includes(id), go: () => onGo(to),
    toggle: (on) => cfg.saveOff(on ? cfg.offFeatures.filter((x) => x !== id) : [...cfg.offFeatures, id]),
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
  const rank = (id: string) => { const i = cfg.order.indexOf(id); return i < 0 ? cfg.order.length + cards.findIndex((c) => c.id === id) : i; };
  const shown = [...cards].sort((a, b) => rank(a.id) - rank(b.id));
  const busy = works.length;
  const doing = busy === 1 ? live[works[0].id]?.activity ?? "Trabalhando" : `Cuidando de ${busy} coisas agora`;
  const model = boot.models.find((m) => m.id === boot.emma.model_id)?.name.replace(/^claude-/, "");
  const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  const facts = [
    model ?? "sem modelo escolhido",
    count(boot.projects.filter((p) => p.kind !== "chat").length, "projeto", "projetos"),
    `US$ ${boot.month_usd.toFixed(2).replace(".", ",")} no mês`,
  ];
  const items: ResumeItem[] = boot.projects.map((project) => {
    const mine = (library ?? []).filter((i) => i.project_id === project.id);
    return {
      project, at: boot.activity[project.id] ?? project.updated_at,
      messages: boot.stats?.[project.id]?.messages ?? 0,
      media: (boot.stats?.[project.id]?.media ?? 0) + mine.filter((i) => i.kind === "imagem").length,
      artifacts: mine.filter((i) => i.kind !== "imagem").length,
      busy: working.has(project.id),
    };
  });
  return (
    <>
      <div className="central-shell">
        <div className="banner">
          <Wallpaper look={look} kind={look.wall === "liso" ? "montanhas" : look.wall} />
          <div className="profile">
            <button className="face-button" aria-label="Foto da Emma" title="Mudar a foto" onClick={onPhoto}><Face look={look} big acting={!!busy} /></button>
            <div className="grow">
              <h1>Emma</h1>
              <p role="status">{busy ? doing : "Livre, pode chamar"}</p>
              <small>{facts.join(" · ")}</small>
            </div>
          </div>
          <button className="icon banner-edit" aria-label={editing ? "Terminar de editar a Central" : "Editar a Central: reordenar, acender e apagar"}
            aria-pressed={editing} title={editing ? "Pronto" : "Editar"} onClick={() => setEditing(!editing)}>
            {editing ? <Check /> : <Pencil />}
          </button>
        </div>
        <div className="central-modules">
          {editing ? (
            <CardEditor cards={shown} mode={cfg.mode} onMode={cfg.setMode} onOrder={cfg.saveOrder} />
          ) : (
            <>
              <AppGrid cards={shown.filter((c) => !c.off || c.locked)} mode={cfg.mode} />
              <ResumeModule items={items} filter={cfg.resumeFilter} setFilter={cfg.setResumeFilter} onOpen={onResume} />
            </>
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
