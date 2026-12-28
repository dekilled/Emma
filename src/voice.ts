import { useEffect, useState } from "react";
import { call } from "./api";
import { toB64 } from "./Files";

/** Taxa que os serviços de transcrição usam por dentro: mandar mais só gasta internet. */
const RATE = 16_000;
export const MAX_SECS = 300;

let ctx: AudioContext | undefined;
/** Precisa ser chamado no toque: sem um gesto o sistema não deixa o som sair. */
export function wake() {
  ctx ??= new AudioContext();
  if (ctx.state !== "running") ctx.resume().catch(() => {});
  return ctx;
}

function wav(parts: Float32Array[], from: number) {
  const all = new Float32Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { all.set(p, at); at += p.length; }
  const step = from / RATE, n = Math.floor(all.length / step), v = new DataView(new ArrayBuffer(44 + n * 2));
  const text = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  text(0, "RIFF"); v.setUint32(4, 36 + n * 2, true); text(8, "WAVEfmt "); v.setUint32(16, 16, true);
  v.setUint16(20, 1, true); v.setUint16(22, 1, true); v.setUint32(24, RATE, true); v.setUint32(28, RATE * 2, true);
  v.setUint16(32, 2, true); v.setUint16(34, 16, true); text(36, "data"); v.setUint32(40, n * 2, true);
  for (let i = 0; i < n; i++) {
    // Média do trecho, para os agudos não virarem chiado.
    const a = Math.floor(i * step), b = Math.max(a + 1, Math.floor((i + 1) * step));
    let s = 0;
    for (let j = a; j < b; j++) s += all[j];
    v.setInt16(44 + i * 2, Math.max(-1, Math.min(1, s / (b - a))) * 32767, true);
  }
  return new Uint8Array(v.buffer);
}

export type Recording = { stop: () => Uint8Array; cancel: () => void };

/** Grava pelo microfone. `onLevel` recebe o volume de 0 a 1 e os segundos já gravados. */
export async function record(onLevel: (level: number, secs: number) => void): Promise<Recording> {
  if (!navigator.mediaDevices?.getUserMedia) throw "Este aparelho não deixa o app usar o microfone.";
  const audio = wake();
  let mic: MediaStream;
  try {
    mic = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
  } catch (e) {
    const name = (e as DOMException).name;
    throw name === "NotAllowedError" ? "O microfone está bloqueado para o Lumna. Libere nas permissões do aparelho e tente de novo."
      : name === "NotFoundError" || name === "OverconstrainedError" ? "Não achei nenhum microfone neste aparelho."
      : `O microfone não abriu: ${(e as Error).message || name}`;
  }
  const from = audio.createMediaStreamSource(mic), tap = audio.createScriptProcessor(4096, 1, 1), parts: Float32Array[] = [];
  let secs = 0;
  tap.onaudioprocess = (e) => {
    const p = e.inputBuffer.getChannelData(0).slice();
    parts.push(p);
    secs += p.length / audio.sampleRate;
    onLevel(Math.min(1, Math.sqrt(p.reduce((n, x) => n + x * x, 0) / p.length) * 5), secs);
  };
  from.connect(tap);
  tap.connect(audio.destination);
  const cancel = () => {
    tap.onaudioprocess = null;
    from.disconnect();
    tap.disconnect();
    mic.getTracks().forEach((t) => t.stop());
  };
  return { cancel, stop: () => { cancel(); return wav(parts, audio.sampleRate); } };
}

export const hear = (w: Uint8Array) => call<string>("hear", { base64: toB64(w) });

/** Tira do texto o que não se fala: marcas, código, endereços e emojis. */
export const plain = (t: string) =>
  t.replace(/```[\s\S]*?(```|$)/g, " ").replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/https?:\/\/\S+/g, "")
    .replace(/^\s*(?:[-*+]|\d+\.|#{1,6}|>)\s+/gm, "").replace(/^[\s|:-]+$/gm, "").replace(/[*_`~|]/g, "").replace(/\p{Extended_Pictographic}/gu, "")
    .replace(/([^\s.!?:;,])[ \t]*\n+/g, "$1.\n").replace(/\s+/g, " ").trim();

/** Pedaços curtos: a fala começa logo e o próximo carrega enquanto este toca. */
export function pieces(t: string, max = 400) {
  const out: string[] = [];
  for (const s of t.match(/[^.!?]+[.!?]*\s*|[.!?]+\s*/g) ?? []) {
    if (out.length && (out[out.length - 1] + s).length <= max) out[out.length - 1] += s;
    else for (let i = 0; i < s.length; i += 1500) out.push(s.slice(i, i + 1500));
  }
  return out.map((s) => s.trim()).filter((s) => /[\p{L}\p{N}]/u.test(s));
}

type Said = { id?: string; loading?: boolean };
let said: Said = {}, turn = 0, playing: AudioBufferSourceNode | undefined;
const seen = new Set<(s: Said) => void>();
const tell = (s: Said) => { said = s; seen.forEach((f) => f(s)); };

export function hush() {
  turn++;
  playing?.stop();
  playing = undefined;
  tell({});
}
/** Fala um texto. Outro pedido, ou `hush`, interrompe este. */
export async function say(id: string, text: string) {
  hush();
  const mine = turn, audio = wake();
  tell({ id, loading: true });
  const load = async (t: string) => {
    const r = await call<{ base64: string }>("speak", { text: t });
    return audio.decodeAudioData(Uint8Array.from(atob(r.base64), (c) => c.charCodeAt(0)).buffer);
  };
  try {
    const all = pieces(plain(text));
    let next = all.length ? load(all[0]) : undefined;
    for (let i = 0; next; i++) {
      const sound = await next;
      if (mine !== turn) return;
      next = i + 1 < all.length ? load(all[i + 1]) : undefined;
      next?.catch(() => {});
      tell({ id });
      await new Promise<void>((done) => {
        playing = audio.createBufferSource();
        playing.buffer = sound;
        playing.onended = () => done();
        playing.connect(audio.destination);
        playing.start();
      });
      if (mine !== turn) return;
    }
  } finally {
    if (mine === turn) { playing = undefined; tell({}); }
  }
}
export function useSaid() {
  const [s, set] = useState(said);
  useEffect(() => { seen.add(set); return () => void seen.delete(set); }, []);
  return s;
}
