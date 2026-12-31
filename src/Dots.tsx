import { Code, Folder, MessageCircle } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

export type Area = "chat" | "projetos" | "code";
export const AREAS: { key: Area; name: string; icon: typeof Code }[] = [
  { key: "chat", name: "Chat", icon: MessageCircle },
  { key: "projetos", name: "Projetos", icon: Folder },
  { key: "code", name: "Code", icon: Code },
];
export const WHERE: Record<Area, string> = { chat: "no Chat", projetos: "em Projetos", code: "no Code" };
/** Medidas do ponto, da barra do atual e do espaço entre eles; as duas primeiras são as do CSS. */
const DOT = 9, BAR = 24, GAP = 10;
/** Centro de cada um quando estão juntos: espaço igual entre os três e o grupo todo no meio da tela. */
const rest = (i: number, now: number) => {
  const before = i * (DOT + GAP) + (i > now ? BAR - DOT : 0);
  return before + (i === now ? BAR : DOT) / 2 - (2 * DOT + BAR + 2 * GAP) / 2;
};
/** Quanto o escolhido fica à vista antes de todos se juntarem. */
const LINGER = 900;

/** Escolher troca de página e a barra é montada de novo; isto deixa o marcador terminar o que mostrava. */
let linger: { over: Area; until: number } | undefined;
const left = () => (linger ? linger.until - Date.now() : 0);

/**
 * Três pontinhos acima da mensagem. Segurar e arrastar abre os três e o que está sob o dedo vira um
 * marcador; soltar escolhe. Um toque simples só abre, e aí cada ponto é um botão, no mouse e no teclado.
 */
export default function Dots({ area, onPick }: { area: Area; onPick: (a: Area) => void }) {
  const [open, setOpen] = useState(left() > 0);
  const [over, setOver] = useState(left() > 0 ? linger!.over : undefined);
  const strip = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(() => Math.min(560, innerWidth - 24));
  const drag = useRef<{ x: number; moved: boolean }>(undefined);
  const timer = useRef(0);
  useLayoutEffect(() => {
    setWidth(strip.current!.clientWidth || 360);
    const ro = new ResizeObserver(([e]) => setWidth(e.contentRect.width));
    ro.observe(strip.current!);
    if (left() > 0) later(left());
    return () => { ro.disconnect(); clearTimeout(timer.current); };
  }, []);

  const later = (ms: number) => {
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => { setOpen(false); setOver(undefined); }, ms);
  };
  const choose = (a: Area) => {
    setOpen(true);
    setOver(a);
    linger = { over: a, until: Date.now() + LINGER };
    later(LINGER);
    onPick(a);
  };
  const under = (x: number) => {
    const at = x - strip.current!.getBoundingClientRect().left;
    return AREAS[Math.max(0, Math.min(2, Math.round(at / (width / 4)) - 1))].key;
  };
  const now = AREAS.findIndex((a) => a.key === area);
  return (
    <div ref={strip} className="dots" data-open={open} role="tablist" aria-label="Áreas"
      onPointerDown={(e) => {
        if (e.button) return;
        clearTimeout(timer.current);
        drag.current = { x: e.clientX, moved: false };
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        if (Math.abs(e.clientX - d.x) > 10) d.moved = true;
        if (d.moved) { setOpen(true); setOver(under(e.clientX)); }
      }}
      onPointerUp={(e) => {
        const d = drag.current;
        drag.current = undefined;
        if (!d) return;
        if (d.moved || open) choose(under(e.clientX));
        else { setOpen(true); later(4000); }
      }}
      onPointerCancel={() => { drag.current = undefined; setOpen(false); setOver(undefined); }}
      onContextMenu={(e) => e.preventDefault()}>
      {AREAS.map(({ key, name, icon: Icon }, i) => {
        const x = open ? ((i + 1) * width) / 4 : width / 2 + rest(i, now);
        return (
          <button key={key} role="tab" aria-selected={key === area} aria-label={name} data-over={key === over}
            style={{ transform: `translateX(${x}px)` }} onFocus={(e) => { if (e.currentTarget.matches(":focus-visible")) { clearTimeout(timer.current); setOpen(true); } }}
            onBlur={() => { if (!drag.current) later(200); }} onClick={(e) => { if (!e.detail) choose(key); }}>
            <span className="pin"><b>{name}</b><i><Icon /></i></span>
            <span className="dot" />
            <span className="tag">{name}</span>
          </button>
        );
      })}
    </div>
  );
}
