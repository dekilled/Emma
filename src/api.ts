import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Provider = { id: string; name: string; kind: string; base_url: string; has_key?: boolean };
export type Model = {
  id: string; provider_id: string; name: string; price_in: number; price_out: number;
  price_cache_read: number; price_cache_write: number; max_output: number; reasoning: boolean;
};
export type Profile = { id: string; key: string; name: string; persona: string; model_id: string | null; effort: string };
export type Project = { id: string; name: string; instructions: string; folder: string; kind: "projeto" | "code" | "chat"; closed: boolean; updated_at: string };
export type LibraryItem = { project_id: string; project: string; path: string; kind: "app" | "texto" | "imagem" | "arquivo"; title: string; excerpt: string; size: number; at: number };
export type Conversation = { id: string; project_id: string; title: string; profile_id: string };
export type Message = { id: string; conversation_id: string; task_id: string | null; role: string; text: string; created_at: string };
export type Status = "running" | "queued" | "done" | "failed" | "stopped" | "interrupted" | "paused_budget";
export type Task = {
  id: string; conversation_id: string; project_id: string; parent_id: string | null; area: string; request: string; status: Status;
  error: string | null; warning: string | null; limit_usd: number; cost_usd: number; created_at: string;
};
export type Action = { id: string; task_id: string; tool: string; target: string; ok: boolean; detail: string };
export type Memory = { work_instructions: string; status: string; where_stopped: string };
export type MemoryItem = { id: string; project_id: string; text: string; done: boolean };
export type Rec = { id: string; project_id: string; story: string; kind: string; name: string; content: string };
export type FileInfo = { path: string; size: number };

/** `now` é o que vale de verdade: a escolha da pessoa ou o padrão do serviço. */
export type Voice = {
  provider_id: string; hear_id: string; hear: string; speak: string; voice: string;
  using: { id: string; name: string } | null; listening: { id: string; name: string } | null;
  now: { hear: string; speak: string; voice: string }; can_hear: boolean; can_speak: boolean;
};
export type Boot = {
  month_usd: number;
  projects: Project[]; activity: Record<string, string>; stats: Record<string, { messages: number; media: number }>; providers: Provider[]; models: Model[]; profiles: Profile[];
  /** Personalidade única, com o modelo e o esforço que valem para toda especialidade que não escolher os seus. */
  emma: { personality: string; model_id: string; effort: string };
  voice: Voice; task_limit_usd: number; idle_secs: number; vault: { persistent: boolean; text: string };
};
export type ProjectData = {
  conversations: Conversation[]; memory: Memory; items: MemoryItem[]; code_memory: Memory; code_items: MemoryItem[]; records: Rec[]; base_files: string[];
  tasks: Task[]; files: FileInfo[]; dirs: string[]; folder: string; sync_error: string | null; spending: { project: number; total: number; month: number };
};
export type ConversationData = { messages: Message[]; tasks: Task[]; actions: Action[] };

export type LumnaEvent =
  | { type: "task"; task: Task }
  | { type: "delta"; task_id: string; text: string }
  | { type: "replace"; task_id: string; text: string }
  | { type: "activity"; task_id: string; text: string }
  | { type: "action"; action: Action }
  | { type: "memory"; project_id: string }
  | { type: "project"; project: Project }
  | { type: "plugin_check"; token: string; id: string }
  | { type: "app_check"; token: string; name: string; path: string };

export const call = <T = void>(cmd: string, args: object = {}) => invoke<T>("lumna", { cmd, args });
export const onEvent = (f: (e: LumnaEvent) => void) => listen<LumnaEvent>("lumna", (e) => f(e.payload));

type Bridge = {
  keepAlive(on: boolean): void; filesDir(): string; canAskFiles(): boolean; askFiles(): void;
  appVersion?(): string; checkUpdate?(): void; downloadUpdate?(): void; installUpdate?(): void;
};

/** Versão desta compilação. Anda junto com package.json, Cargo.toml e tauri.conf.json. */
export const APP_VERSION = "0.5.2";

export type UpdateEvent =
  | { type: "checked"; available: boolean; version: string; versionCode: number; notes: string; published_at: string }
  | { type: "progress"; percent: number }
  | { type: "ready"; version: string }
  | { type: "permission" }
  | { type: "error"; message: string };

/** A atualização roda no lado Android da ponte; a tela só comanda e mostra o andamento. */
export const canUpdate = () => !!bridge()?.checkUpdate;
export function installedVersion(): { version: string; versionCode?: number } {
  try {
    const v = JSON.parse(bridge()?.appVersion?.() ?? "{}");
    return { version: v.version || APP_VERSION, versionCode: v.versionCode };
  } catch {
    return { version: APP_VERSION };
  }
}
export const checkUpdate = () => bridge()?.checkUpdate?.();
export const downloadUpdate = () => bridge()?.downloadUpdate?.();
export const installUpdate = () => bridge()?.installUpdate?.();
export function onUpdate(f: (e: UpdateEvent) => void) {
  const handler = (e: Event) => f((e as CustomEvent<UpdateEvent>).detail);
  window.addEventListener("lumna-update", handler);
  return () => window.removeEventListener("lumna-update", handler);
}
const bridge = () => (window as unknown as { LumnaAndroid?: Bridge }).LumnaAndroid;

/** No Android, guarda os projetos em Documentos/Lumna assim que a pessoa permite. */
export async function useDocuments() {
  const dir = bridge()?.filesDir();
  if (dir) await call("storage_use", { dir });
  return !!dir;
}
/** Os projetos ainda estão escondidos na área interna do app e dá para pedir acesso. */
export const filesHidden = () => !!bridge()?.canAskFiles() && !bridge()!.filesDir();
export const askFiles = () => bridge()?.askFiles();

/** No Android, uma notificação fixa mantém a tarefa viva com o app em segundo plano. */
export function keepAlive(on: boolean) {
  bridge()?.keepAlive(on);
}

export const isAndroid = /Android/.test(navigator.userAgent);
export const usd = (v: number) =>
  "US$ " + v.toLocaleString("pt-BR", { minimumFractionDigits: 2, maximumFractionDigits: v < 1 ? 4 : 2 });

export type PluginSetting = { key: string; label: string; kind: "text" | "number" | "boolean" | "select"; options?: string[]; default?: unknown };
export type PluginTool = { name: string; description: string; input_schema?: object; action: { kind: string; [k: string]: unknown } };
export type PluginManifest = {
  id: string; name: string; description: string; icon: string; version: string;
  permissions: string[]; settings: PluginSetting[]; tools: PluginTool[];
};
export type PluginCheck = { problems: string[]; dead: string[]; buttons: number };
export type Plugin = { manifest: PluginManifest; enabled: boolean; settings: Record<string, unknown> };

/** Notificação de plug-in: no Android vai para a barra; no resto, o navegador decide. */
export function notifyUser(title: string, body: string) {
  const b = bridge() as (Bridge & { notify?(t: string, b: string): void }) | undefined;
  if (b?.notify) return b.notify(title, body);
  if ("Notification" in window) {
    if (Notification.permission === "granted") new Notification(title, { body });
    else Notification.requestPermission().then((p) => { if (p === "granted") new Notification(title, { body }); });
  }
}
