import { open } from "@tauri-apps/plugin-dialog";
import { readFile } from "@tauri-apps/plugin-fs";
import { ImagePlus } from "lucide-react";
import { useState } from "react";
import { isAndroid } from "./api";

export type Look = { theme: "dark" | "light" | "auto"; accent: string; wall: string; image?: string; font: string; size: number; control: string };

export const ACCENTS = [["Índigo", "#8b8cfb"], ["Violeta", "#b682f8"], ["Rosa", "#f07fb4"], ["Azul", "#62acf7"], ["Menta", "#62d6b0"], ["Lima", "#b3dc62"], ["Amarelo", "#efcc5c"]];
export const WALLS = [["montanhas", "Montanhas"], ["mar", "Mar à noite"], ["dunas", "Dunas"], ["liso", "Liso"]];
const FONTS: Record<string, string> = {
  Figtree: '"Figtree Variable"', Nunito: '"Nunito Variable"', Literata: '"Literata Variable"', "Do sistema": "system-ui",
};
const CONTROLS: Record<string, string> = { Compacto: "36px", Médio: "42px", Grande: "50px" };
const START: Look = { theme: "dark", accent: ACCENTS[0][1], wall: "montanhas", font: "Figtree", size: 16, control: "Médio" };

export function loadLook(): Look {
  try {
    return { ...START, ...JSON.parse(localStorage.getItem("look") ?? "{}") };
  } catch {
    return START;
  }
}

const light = matchMedia("(prefers-color-scheme: light)");
export function applyLook(l: Look) {
  const r = document.documentElement;
  r.dataset.theme = l.theme === "auto" ? (light.matches ? "light" : "dark") : l.theme;
  r.style.setProperty("--accent", l.accent);
  r.style.setProperty("--ctl", CONTROLS[l.control] ?? CONTROLS.Médio);
  r.style.fontSize = `${l.size}px`;
  r.style.setProperty("--font", FONTS[l.font] ?? FONTS.Figtree);
}
light.addEventListener("change", () => applyLook(loadLook()));

/** Desenhos feitos com a cor de destaque, então trocam de cor junto com o resto. */
export function Wallpaper({ look, kind = look.wall }: { look: Look; kind?: string }) {
  if (kind === "imagem") return look.image ? <img className="wall" src={look.image} alt="" /> : null;
  if (kind === "liso") return null;
  const layer = (n: number, d: string) => <path key={n} className={`w${n}`} d={d} />;
  return (
    <svg className="wall" viewBox="0 0 1200 800" preserveAspectRatio="xMidYMax slice" aria-hidden>
      <rect className="w0" width="1200" height="800" />
      {[[120, 90], [260, 180], [410, 70], [560, 150], [980, 110], [1090, 240], [700, 60], [340, 290], [1040, 40], [60, 260]].map(([x, y], i) => <circle key={x} className="star" cx={x} cy={y} r={i % 3 ? 1.6 : 2.6} />)}
      <circle className="disc" cx="830" cy="230" r="66" />
      {kind === "montanhas" && [
        layer(1, "M0 520 L150 380 L250 450 L420 270 L560 430 L690 340 L860 480 L1000 330 L1200 500 V800 H0Z"),
        layer(2, "M0 610 L130 520 L290 590 L470 420 L640 590 L800 470 L960 600 L1090 510 L1200 590 V800 H0Z"),
        layer(3, "M0 690 Q160 590 330 660 T660 640 T980 680 T1200 640 V800 H0Z"),
      ]}
      {kind === "mar" && [
        layer(1, "M0 440 H1200 V800 H0Z"),
        layer(2, "M0 560 Q150 530 300 560 T600 560 T900 560 T1200 560 V800 H0Z"),
        layer(3, "M0 680 Q200 640 400 680 T800 680 T1200 670 V800 H0Z"),
        <path key="glow" className="glow" d="M790 452 h80 M770 480 h120 M800 508 h70 M760 540 h140 M806 576 h56" />,
      ]}
      {kind === "dunas" && [
        layer(1, "M0 500 C200 360 420 380 640 490 S1040 540 1200 420 V800 H0Z"),
        layer(2, "M0 560 C260 640 420 500 700 560 S1060 690 1200 590 V800 H0Z"),
        layer(3, "M0 720 C240 600 480 740 760 680 S1100 640 1200 700 V800 H0Z"),
      ]}
    </svg>
  );
}

async function shrink(bytes: Uint8Array): Promise<string> {
  const img = await createImageBitmap(new Blob([bytes as BlobPart]));
  const k = Math.min(1, 1600 / Math.max(img.width, img.height));
  const c = document.createElement("canvas");
  c.width = Math.round(img.width * k);
  c.height = Math.round(img.height * k);
  c.getContext("2d")!.drawImage(img, 0, 0, c.width, c.height);
  return c.toDataURL("image/jpeg", 0.82);
}

export function LookPage({ look, onChange }: { look: Look; onChange: (l: Look) => void }) {
  const [error, setError] = useState("");
  const set = (p: Partial<Look>) => {
    const next = { ...look, ...p };
    try {
      localStorage.setItem("look", JSON.stringify(next));
      setError("");
    } catch {
      return setError("Esta imagem não coube no aparelho. Escolha uma menor.");
    }
    applyLook(next);
    onChange(next);
  };
  async function image() {
    try {
      const f = await open(isAndroid ? {} : { filters: [{ name: "Imagens", extensions: ["png", "jpg", "jpeg", "webp"] }] });
      if (f) set({ image: await shrink(await readFile(f)), wall: "imagem" });
    } catch {
      setError("Não consegui abrir essa imagem.");
    }
  }
  const pick = (label: string, value: string, options: string[], on: (v: string) => void) => (
    <div className="setting">
      <h2>{label}</h2>
      <div className="chips" role="radiogroup" aria-label={label}>
        {options.map((o) => <button key={o} role="radio" aria-checked={o === value} onClick={() => on(o)}>{o}</button>)}
      </div>
    </div>
  );
  const themes: Record<string, Look["theme"]> = { Escuro: "dark", Claro: "light", "Igual ao aparelho": "auto" };
  return (
    <>
      <div className="sample" aria-hidden>
        <Wallpaper look={look} />
        <div className="mine">Bora mudar a cara desse app?</div>
        <div className="hers bubble"><p>Bora! Mexe aí embaixo que eu já me visto.</p></div>
      </div>
      <div className="setting">
        <h2>Cor de destaque</h2>
        <div className="swatches" role="radiogroup" aria-label="Cor de destaque">
          {ACCENTS.map(([n, c]) => <button key={c} role="radio" aria-checked={c === look.accent} aria-label={n} title={n} style={{ background: c }} onClick={() => set({ accent: c })} />)}
        </div>
      </div>
      <div className="setting">
        <h2>Papel de parede</h2>
        <div className="walls" role="radiogroup" aria-label="Papel de parede">
          {WALLS.map(([k, n]) => <button key={k} role="radio" aria-checked={k === look.wall} onClick={() => set({ wall: k })}><Wallpaper look={look} kind={k} /><span>{n}</span></button>)}
          {look.image && <button role="radio" aria-checked={look.wall === "imagem"} onClick={() => set({ wall: "imagem" })}><Wallpaper look={look} kind="imagem" /><span>Sua imagem</span></button>}
          <button onClick={image}><ImagePlus /><span>{look.image ? "Trocar imagem" : "Escolher imagem"}</span></button>
        </div>
        {error && <p className="form-error" role="alert">{error}</p>}
      </div>
      {pick("Tema", Object.keys(themes).find((k) => themes[k] === look.theme)!, Object.keys(themes), (v) => set({ theme: themes[v] }))}
      {pick("Fonte", look.font, Object.keys(FONTS), (v) => set({ font: v }))}
      <div className="setting">
        <h2><label htmlFor="tamanho">Tamanho do texto</label></h2>
        <div className="slider"><small aria-hidden>A</small><input id="tamanho" type="range" min={13} max={22} value={look.size} onChange={(e) => set({ size: Number(e.target.value) })} /><big aria-hidden>A</big><output>{look.size}</output></div>
      </div>
      {pick("Tamanho dos botões", look.control, Object.keys(CONTROLS), (v) => set({ control: v }))}
    </>
  );
}
