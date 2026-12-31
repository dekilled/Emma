import { X } from "lucide-react";
import { ReactNode, useEffect, useRef, useState } from "react";

/** Telas abertas, da mais antiga para a de cima. Só a de cima reage ao voltar. */
const stack: { close: () => void }[] = [];
let ignore = 0;
let extra = 0;
/** Fechar duas telas juntas volta duas casas de uma vez: dois back() seguidos podem virar um só. */
function forget() {
  if (extra++) return;
  queueMicrotask(() => {
    ignore++;
    history.go(-extra);
    extra = 0;
  });
}
addEventListener("popstate", () => {
  if (ignore > 0) ignore--;
  else stack.pop()?.close();
});
addEventListener("keydown", (e) => {
  if (e.key === "Escape") stack.at(-1)?.close();
});

/** O botão voltar do Android fecha a tela aberta em vez de sair do app. */
export function useBack(open: boolean, close: () => void) {
  const ref = useRef(close);
  ref.current = close;
  useEffect(() => {
    if (!open) return;
    const me = { close: () => ref.current() };
    stack.push(me);
    history.pushState({ lumna: true }, "");
    return () => {
      const i = stack.indexOf(me);
      if (i < 0) return;
      stack.splice(i, 1);
      forget();
    };
  }, [open]);
}

export function Sheet({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  return (
    <div className="sheet" role="dialog" aria-modal="true" aria-label={title}>
      <header>
        <h1>{title}</h1>
        <button className="icon" aria-label="Fechar" onClick={onClose}><X /></button>
      </header>
      <div className="sheet-body">{children}</div>
    </div>
  );
}

export function Confirm({ text, yes, onYes, onNo }: { text: string; yes: string; onYes: () => void; onNo: () => void }) {
  return (
    <div className="confirm-back" onClick={onNo}>
      <div className="confirm" role="alertdialog" aria-modal="true" onClick={(e) => e.stopPropagation()}>
        <p>{text}</p>
        <div className="buttons">
          <button autoFocus onClick={onNo}>Cancelar</button>
          <button className="danger" onClick={onYes}>{yes}</button>
        </div>
      </div>
    </div>
  );
}

/** Pergunta um nome ou um destino. */
export function Prompt({ title, value, options, yes, onYes, onNo }: { title: string; value: string; options?: string[]; yes: string; onYes: (v: string) => void; onNo: () => void }) {
  const [v, setV] = useState(value);
  return (
    <div className="confirm-back" onClick={onNo}>
      <form className="confirm" role="dialog" aria-modal="true" aria-label={title} onClick={(e) => e.stopPropagation()} onSubmit={(e) => { e.preventDefault(); if (options || v.trim()) onYes(v.trim()); }}>
        <Field label={title}>
          {options ? (
            <select value={v} onChange={(e) => setV(e.target.value)}>{options.map((o) => <option key={o} value={o}>{o || "Pasta do projeto"}</option>)}</select>
          ) : (
            <input autoFocus value={v} onChange={(e) => setV(e.target.value)} onFocus={(e) => e.target.setSelectionRange(0, v.includes(".") ? v.lastIndexOf(".") : v.length)} />
          )}
        </Field>
        <div className="buttons">
          <button type="button" onClick={onNo}>Cancelar</button>
          <button className="primary">{yes}</button>
        </div>
      </form>
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {hint && <small>{hint}</small>}
    </label>
  );
}
