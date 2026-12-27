import { X } from "lucide-react";
import { ReactNode, useEffect, useRef } from "react";

/** O botão voltar do Android fecha a tela aberta em vez de sair do app. */
export function useBack(open: boolean, close: () => void) {
  const ref = useRef(close);
  ref.current = close;
  useEffect(() => {
    if (!open) return;
    let popped = false;
    history.pushState({ lumna: true }, "");
    const pop = () => { popped = true; ref.current(); };
    const key = (e: KeyboardEvent) => e.key === "Escape" && ref.current();
    addEventListener("popstate", pop);
    addEventListener("keydown", key);
    return () => {
      removeEventListener("popstate", pop);
      removeEventListener("keydown", key);
      if (!popped) history.back();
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

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {hint && <small>{hint}</small>}
    </label>
  );
}
