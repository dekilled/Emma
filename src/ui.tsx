import { X } from "lucide-react";
import { ReactNode, useEffect, useRef, useState } from "react";

/** Pede arquivos à pessoa. O tipo e o tamanho são vistos antes de ler: um vídeo inteiro na memória
 *  fecha o app no celular. No Android o seletor esconde .md e .xml, então `types` só é conferido na volta. */
export function pickFiles({ image, types, max, multiple }: { image?: boolean; types?: string[]; max: number; multiple?: boolean }): Promise<File[]> {
  return new Promise((ok, no) => {
    const input = document.createElement("input");
    input.type = "file";
    input.hidden = true;
    input.multiple = !!multiple;
    if (image) input.accept = "image/*";
    else if (types && !/Android/i.test(navigator.userAgent)) input.accept = types.map((t) => "." + t).join(",");
    input.onchange = () => {
      const got = [...(input.files ?? [])];
      input.remove();
      for (const f of got) {
        if (image && !f.type.startsWith("image/")) return no(`"${f.name}" não é uma imagem. Escolha uma foto ou um desenho.`);
        if (types && !types.some((t) => f.name.toLowerCase().endsWith("." + t))) return no(`"${f.name}" não serve aqui. O arquivo precisa terminar em ${types.map((t) => "." + t).join(" ou ")}.`);
        if (f.size > max * 1e6) return no(`"${f.name}" tem ${Math.ceil(f.size / 1e6)} MB. Aqui cabem até ${max} MB.`);
      }
      ok(got);
    };
    input.addEventListener("cancel", () => { input.remove(); ok([]); });
    document.body.append(input);
    input.click();
  });
}
export const bytesOf = async (f: File) => new Uint8Array(await f.arrayBuffer());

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
