import { convertFileSrc } from "@tauri-apps/api/core";
import { ArrowLeft, Maximize2, RotateCw, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { call, Project } from "./api";
import { useBack } from "./ui";

/** Usa em tela cheia um app web do projeto. A moldura é isolada: não alcança o Lumna nem as chaves. */
export default function Preview({ project, path, onClose, onFix }: { project: Project; path: string; onClose: () => void; onFix: (text: string) => Promise<void> }) {
  const [src, setSrc] = useState("");
  const [turn, setTurn] = useState(0);
  const [full, setFull] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const frame = useRef<HTMLIFrameElement>(null);
  useBack(true, onClose);

  useEffect(() => {
    setErrors([]);
    call<string>("preview_open", { project_id: project.id, path })
      .then((name) => setSrc(convertFileSrc(name, "previa")))
      .catch((e) => setErrors([String(e)]));
  }, [project.id, path, turn]);

  useEffect(() => {
    const on = (e: MessageEvent) => {
      const m = e.source === frame.current?.contentWindow ? e.data?.lumna : undefined;
      if (typeof m?.error === "string") setErrors((x) => (x.includes(m.error) || x.length >= 5 ? x : [...x, m.error]));
      if (m?.save) call("preview_save", { project_id: project.id, data: m.save }).catch((x) => setErrors((l) => [...l, String(x)]));
    };
    addEventListener("message", on);
    return () => removeEventListener("message", on);
  }, [project.id]);

  return (
    <div className="viewer preview" role="dialog" aria-modal="true" aria-label={`Prévia de ${path}`}>
      {full ? (
        <button className="icon leave-full" aria-label="Mostrar a barra" onClick={() => setFull(false)}><X /></button>
      ) : (
        <header>
          <button className="icon" aria-label="Fechar prévia" onClick={onClose}><ArrowLeft /></button>
          <strong title={path}>{path}</strong>
          <button className="icon" aria-label="Recarregar" title="Recarregar" onClick={() => setTurn(turn + 1)}><RotateCw /></button>
          <button className="icon" aria-label="Tela toda" title="Tela toda" onClick={() => setFull(true)}><Maximize2 /></button>
        </header>
      )}
      {src && <iframe key={turn} ref={frame} src={src} title={path} sandbox="allow-scripts allow-forms allow-modals" allow="fullscreen; autoplay" />}
      {errors.length > 0 && (
        <div className="preview-errors" role="alert">
          <ul>{errors.map((e) => <li key={e}>{e}</li>)}</ul>
          <div className="buttons">
            <button onClick={() => setErrors([])}>Dispensar</button>
            <button className="primary" onClick={() => onFix(`Abri ${path} na prévia e deu erro. Corrige, por favor:\n${errors.map((e) => "- " + e).join("\n")}`).then(onClose).catch((e) => setErrors([String(e)]))}>Pedir para a Emma corrigir</button>
          </div>
        </div>
      )}
    </div>
  );
}
