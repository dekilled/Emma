import { ImagePlus } from "lucide-react";
import { useState } from "react";
import { pickFiles } from "./ui";

export type Look = { theme: "dark" | "light" | "auto"; accent: string; wall: string; image?: string; font: string; size: number; control: string; buttons: "fundo" | "transparente" | "cor"; buttonColor: string; /** Foto da Emma, só neste aparelho. */ photo?: string };

export const ACCENTS = [["Índigo", "#8b8cfb"], ["Violeta", "#b682f8"], ["Rosa", "#f07fb4"], ["Azul", "#62acf7"], ["Menta", "#62d6b0"], ["Lima", "#b3dc62"], ["Amarelo", "#efcc5c"]];
export const WALLS = [["montanhas", "Montanhas"], ["mar", "Mar à noite"], ["dunas", "Dunas"], ["liso", "Liso"]];
const FONTS: Record<string, string> = {
  Figtree: '"Figtree Variable"', Nunito: '"Nunito Variable"', Literata: '"Literata Variable"', "Do sistema": "system-ui",
};
const CONTROLS: Record<string, string> = { Compacto: "36px", Médio: "42px", Grande: "50px" };
const START: Look = { theme: "dark", accent: ACCENTS[0][1], wall: "montanhas", font: "Figtree", size: 16, control: "Médio", buttons: "fundo", buttonColor: "#3d4470" };
const BUTTONS: Record<string, Look["buttons"]> = { "Com fundo": "fundo", Transparentes: "transparente", "Cor escolhida": "cor" };
const BUTTON_COLORS = [["Azul-noite", "#3d4470"], ["Grafite", "#3a3f48"], ["Preto", "#101218"], ["Branco", "#f3f4f8"], ...ACCENTS];

export function loadLook(): Look {
  try {
    return { ...START, ...JSON.parse(localStorage.getItem("look") ?? "{}") };
  } catch {
    return START;
  }
}

const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
/** Texto escuro lê melhor que branco sobre esta cor? */
const bright = (hex: string) => {
  const [r, g, b] = rgb(hex).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179;
};
type Hsl = { h: number; s: number; l: number };
function toHsl(hex: string): Hsl {
  const [r, g, b] = rgb(hex);
  const max = Math.max(r, g, b), d = max - Math.min(r, g, b), l = max - d / 2;
  const h = !d ? 0 : max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return { h: Math.round(h * 60), s: Math.round(d ? (d / (1 - Math.abs(2 * l - 1))) * 100 : 0), l: Math.round(l * 100) };
}
function toHex({ h, s, l }: Hsl) {
  const a = (s / 100) * Math.min(l / 100, 1 - l / 100);
  return "#" + [0, 8, 4].map((n) => {
    const k = (n + h / 30) % 12;
    return Math.round(255 * (l / 100 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1)))).toString(16).padStart(2, "0");
  }).join("");
}

/** Cores prontas e um ajuste livre. O seletor de cor do sistema não abre dentro do app no Android. */
function ColorPick({ label, value, colors, onChange }: { label: string; value: string; colors: string[][]; onChange: (hex: string) => void }) {
  // Cinza não guarda o tom; sem isto a barra voltaria para o vermelho ao clarear tudo.
  const [c, setC] = useState(() => toHsl(value));
  const slide = (p: Partial<Hsl>) => { const n = { ...c, ...p }; setC(n); onChange(toHex(n)); };
  const bar = (name: string, k: keyof Hsl, max: number, stops: string) => (
    <label>{name}<input type="range" min={0} max={max} value={c[k]} style={{ background: `linear-gradient(to right, ${stops})` }} onChange={(e) => slide({ [k]: Number(e.target.value) })} /></label>
  );
  return (
    <div className="color">
      <div className="swatches" role="radiogroup" aria-label={label}>
        {colors.map(([n, hex]) => <button key={hex} role="radio" aria-checked={hex === value} aria-label={n} title={n} style={{ background: hex }} onClick={() => { setC(toHsl(hex)); onChange(hex); }} />)}
      </div>
      {bar("Tom", "h", 359, [0, 60, 120, 180, 240, 300, 359].map((h) => `hsl(${h} 75% 58%)`).join(", "))}
      {bar("Força", "s", 100, `hsl(${c.h} 0% ${c.l}%), hsl(${c.h} 100% ${c.l}%)`)}
      {bar("Luz", "l", 100, `#000, hsl(${c.h} ${c.s}% 50%), #fff`)}
    </div>
  );
}

const light = matchMedia("(prefers-color-scheme: light)");
export function applyLook(l: Look) {
  const r = document.documentElement;
  r.dataset.theme = l.theme === "auto" ? (light.matches ? "light" : "dark") : l.theme;
  r.style.setProperty("--accent", l.accent);
  r.style.setProperty("--ctl", CONTROLS[l.control] ?? CONTROLS.Médio);
  r.style.fontSize = `${l.size}px`;
  r.dataset.buttons = l.buttons;
  r.style.setProperty("--picked", l.buttonColor);
  r.style.setProperty("--on-picked", bright(l.buttonColor) ? "#0b0e1c" : "#fff");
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

/** A bolha de perfil da Emma. Sem foto escolhida, é a lua do app. */
export function Face({ look, big, acting }: { look: Look; big?: boolean; acting?: boolean }) {
  return <span className="face" data-big={!!big} data-acting={!!acting} aria-hidden>{look.photo ? <img src={look.photo} alt="" /> : <span className="moon" />}</span>;
}

/** Quadrado do meio, um pouco para cima: é onde costuma ficar o rosto. */
async function portrait(file: File): Promise<string> {
  return paint(file, (w, h) => { const side = Math.min(w, h), to = Math.min(384, side); return [(w - side) / 2, (h - side) * 0.2, side, side, to, to]; }, 0.86);
}

const shrink = (file: File) => paint(file, (w, h) => { const k = Math.min(1, 1600 / Math.max(w, h)); return [0, 0, w, h, Math.round(w * k), Math.round(h * k)]; }, 0.82);

/** Redesenha a imagem menor. `cut` diz o recorte de origem e o tamanho final. */
async function paint(file: File, cut: (w: number, h: number) => [number, number, number, number, number, number], quality: number): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    await new Promise((ok, no) => { img.onload = ok; img.onerror = () => no(`Não consegui abrir "${file.name}". Tente uma foto em JPG ou PNG.`); img.src = url; });
    const [x, y, w, h, tw, th] = cut(img.naturalWidth, img.naturalHeight);
    const c = document.createElement("canvas");
    c.width = Math.max(1, tw);
    c.height = Math.max(1, th);
    c.getContext("2d")!.drawImage(img, x, y, w, h, 0, 0, c.width, c.height);
    return c.toDataURL("image/jpeg", quality);
  } finally {
    URL.revokeObjectURL(url);
  }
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
  async function pickImage(use: (f: File) => Promise<Partial<Look>>) {
    setError("");
    try {
      const [f] = await pickFiles({ image: true, max: 60 });
      if (f) set(await use(f));
    } catch (e) {
      setError(String(e));
    }
  }
  const image = () => pickImage(async (b) => ({ image: await shrink(b), wall: "imagem" }));
  const photo = () => pickImage(async (b) => ({ photo: await portrait(b) }));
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
        <div className="buttons start"><button tabIndex={-1}>Um botão</button><button className="primary" tabIndex={-1}>Principal</button></div>
      </div>
      <div className="setting">
        <h2>Foto da Emma</h2>
        <div className="photo-row">
          <Face look={look} big />
          <div className="buttons start">
            <button onClick={photo}><ImagePlus /> {look.photo ? "Trocar foto" : "Escolher foto"}</button>
            {look.photo && <button onClick={() => set({ photo: undefined })}>Tirar foto</button>}
          </div>
        </div>
        <p className="dim">Aparece no topo da Central e das conversas. Fica só neste aparelho.</p>
      </div>
      <div className="setting">
        <h2>Cor de destaque</h2>
        <div className="swatches" role="radiogroup" aria-label="Cor de destaque">
          {ACCENTS.map(([n, c]) => <button key={c} role="radio" aria-checked={c === look.accent} aria-label={n} title={n} style={{ background: c }} onClick={() => set({ accent: c })} />)}
        </div>
      </div>
      {pick("Botões", Object.keys(BUTTONS).find((k) => BUTTONS[k] === look.buttons)!, Object.keys(BUTTONS), (v) => set({ buttons: BUTTONS[v] }))}
      {look.buttons === "cor" && <div className="setting"><h2>Cor dos botões</h2><ColorPick label="Cor dos botões" value={look.buttonColor} colors={BUTTON_COLORS} onChange={(buttonColor) => set({ buttonColor })} /></div>}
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
