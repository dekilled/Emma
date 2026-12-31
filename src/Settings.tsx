import { open, save } from "@tauri-apps/plugin-dialog";
import { readFile, writeFile } from "@tauri-apps/plugin-fs";
import { ArrowRightLeft, AudioLines, CheckCircle2, ChevronDown, ChevronRight, Brain, Download, FileDown, FileUp, Folder, FolderOpen, Gauge, GitBranch, HardDrive, KeyRound, Pencil, Play, Plus, RefreshCw, Sparkles, Trash2 } from "lucide-react";
import { FormEvent, useEffect, useState } from "react";
import { Boot, call, canUpdate, checkUpdate, downloadUpdate, filesHidden, installUpdate, installedVersion, isAndroid, MemoryItem, Model, onUpdate, Profile, Project, Provider, UpdateEvent } from "./api";
import { pickedName, ShowFolder, toB64 } from "./Files";
import { Field, Sheet } from "./ui";
import { say, wake } from "./voice";

type Ask = (a: { text: string; yes: string; run: () => void }) => void;

function useSave(reload: () => Promise<void>) {
  const [state, setState] = useState<{ error?: string; ok?: boolean }>({});
  const run = async (f: () => Promise<unknown>) => {
    try {
      await f();
      await reload();
      setState({ ok: true });
      setTimeout(() => setState({}), 2500);
      return true;
    } catch (e) {
      setState({ error: String(e) });
      return false;
    }
  };
  const note = state.error ? <p className="form-error" role="alert">{state.error}</p> : state.ok ? <p className="form-ok" role="status">Salvo</p> : null;
  return { run, note };
}

/** Lê um .md ou .xml com nome, provedor e chave. O conteúdo vai direto para o núcleo e não fica na tela. */
export function ImportProvider({ reload }: { reload: () => Promise<void> }) {
  const [state, setState] = useState<{ error?: string; ok?: string }>({});
  async function importar() {
    try {
      // No Android o seletor pode esconder .md e .xml conforme o app que criou o arquivo, então mostra todos.
      const f = await open(isAndroid ? {} : { filters: [{ name: "Provedores", extensions: ["md", "xml", "txt"] }] });
      if (!f) return;
      const text = new TextDecoder().decode(await readFile(f));
      const done = await call<{ name: string; has_model: boolean }[]>("providers_import", { text });
      const bare = done.filter((d) => !d.has_model).map((d) => d.name);
      setState({
        ok: `${done.map((d) => d.name).join(", ")}: importado, com a chave guardada neste aparelho.`
          + (bare.length ? ` Falta cadastrar um modelo em ${bare.join(", ")}.` : "")
          + " O arquivo ainda tem a chave escrita, então guarde ou apague.",
      });
      await reload();
    } catch (e) {
      setState({ error: String(e) });
    }
  }
  async function modelo() {
    try {
      const to = await save({ defaultPath: "provedor.md", filters: [{ name: "Markdown", extensions: ["md"] }] });
      if (!to) return;
      await writeFile(to, new TextEncoder().encode(await call<string>("providers_template")));
      setState({ ok: "Modelo salvo. Preencha com a sua chave e importe aqui." });
    } catch (e) {
      setState({ error: String(e) });
    }
  }
  return (
    <div className="stack">
      <div className="inline wrap">
        <button type="button" onClick={importar}><FileUp /> Importar provedor</button>
        <button type="button" className="quiet" onClick={modelo}><FileDown /> Salvar arquivo modelo</button>
      </div>
      {state.error && <p className="form-error" role="alert">{state.error}</p>}
      {state.ok && <p className="form-ok" role="status">{state.ok}</p>}
    </div>
  );
}

export type Section = "models" | "voice" | "emma" | "memory" | "limits" | "storage" | "update";
export const SECTIONS: { key: Section; name: string; hint: string; icon: typeof Plus }[] = [
  { key: "models", name: "Modelos e chaves", hint: "Provedores, preços e importação", icon: KeyRound },
  { key: "voice", name: "Voz", hint: "Mandar áudio e ouvir a Emma", icon: AudioLines },
  { key: "emma", name: "Personalidade", hint: "O jeito da Emma, especialidades e importação por XML", icon: Sparkles },
  { key: "memory", name: "Memória geral", hint: "O que a Emma lembra em todas as conversas", icon: Brain },
  { key: "limits", name: "Limites", hint: "Gasto por trabalho e tempo de espera", icon: Gauge },
  { key: "storage", name: "Armazenamento", hint: "Onde seus projetos ficam", icon: HardDrive },
  { key: "update", name: "Atualizações", hint: "Versão do app e novas versões", icon: RefreshCw },
];

export function Settings({ boot, section, onSection, reload, onAsk }: { boot: Boot; section?: Section; onSection: (s: Section) => void; reload: () => Promise<void>; onAsk: Ask }) {
  const [adding, setAdding] = useState(false);
  const [round, setRound] = useState(0);
  if (section === "models") {
    const importBlock = (
      <section className="section-card secondary-card stack">
        <h2 className="section-label">Arquivo de provedor</h2>
        <p className="dim">Importe de um arquivo .md ou .xml com nome, provedor e chave, ou preencha nos cartões acima.</p>
        <ImportProvider reload={async () => { await reload(); setRound((n) => n + 1); }} />
      </section>
    );
    const activeModel = boot.models.find((m) => m.id === boot.emma.model_id);
    const activeProvider = boot.providers.find((p) => p.id === activeModel?.provider_id);
    return (
      <>
        <section className="provider-hero">
          <span className="provider-hero-icon"><KeyRound /></span>
          <span className="grow">
            <b>{activeProvider ? `${activeProvider.name} está no comando` : "Nenhum provedor no comando ainda"}</b>
            <small>{activeModel ? `A Emma responde com ${activeModel.name}.` : "Cadastre um provedor e um modelo para a Emma responder."}</small>
          </span>
          <span className="provider-hero-count">{boot.providers.length} {boot.providers.length === 1 ? "provedor" : "provedores"} · {boot.models.length} {boot.models.length === 1 ? "modelo" : "modelos"}</span>
        </section>
        <p className={boot.vault.persistent ? "dim" : "note warn"}>{boot.vault.text}</p>
        {!boot.providers.length && importBlock}
        {boot.providers.map((p) => <ProviderCard key={p.id + round} p={p} boot={boot} reload={reload} onAsk={onAsk} active={p.id === activeProvider?.id} />)}
        {adding ? (
          <ProviderCard p={{ id: "", name: "", kind: "openai", base_url: "https://" }} boot={boot} reload={async () => { await reload(); setAdding(false); }} onAsk={onAsk} />
        ) : (
          <button className="add-dashed" onClick={() => setAdding(true)}><Plus /> Outro provedor</button>
        )}
        {!!boot.providers.length && importBlock}
      </>
    );
  }
  if (section === "emma")
    return (
      <>
        <Personality key={round} boot={boot} reload={reload} onAsk={onAsk} />
        <ImportEmma reload={async () => { await reload(); setRound((n) => n + 1); }} />
      </>
    );
  if (section === "voice") return <VoiceForm boot={boot} reload={reload} />;
  if (section === "memory") return <General />;
  if (section === "limits") return <Limits boot={boot} reload={reload} />;
  if (section === "update") return <Updates />;
  if (section === "storage")
    return (
      <>
        {filesHidden() && <ShowFolder />}
        <p className="dim">Cada projeto e cada conversa solta tem a própria pasta, com arquivos comuns que qualquer explorador abre.</p>
        <ul className="plain tiles">
          {boot.projects.map((p) => (
            <li key={p.id} className="tile"><div className="storage-row grow"><Folder /><span className="grow"><b>{p.name}</b><small className="path trunc" title={p.folder}>{p.folder}</small></span></div></li>
          ))}
        </ul>
      </>
    );
  return (
    <ul className="plain tiles">
      {SECTIONS.map(({ key, name, hint, icon: Icon }) => (
        <li key={key} className="tile"><button className="open" onClick={() => onSection(key)}><Icon /><span className="grow"><b>{name}</b><small>{hint}</small></span><ChevronRight className="chev" aria-hidden /></button></li>
      ))}
    </ul>
  );
}

type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "current"; version: string }
  | { kind: "available"; version: string; notes: string; published_at: string }
  | { kind: "downloading"; version: string; notes: string; published_at: string; percent: number }
  | { kind: "ready"; version: string }
  | { kind: "permission"; version: string }
  | { kind: "error"; message: string };

function Updates() {
  const [state, setState] = useState<UpdateState>({ kind: "idle" });
  const installed = installedVersion();
  useEffect(() => onUpdate((e: UpdateEvent) => {
    if (e.type === "checked")
      setState(e.available
        ? { kind: "available", version: e.version, notes: e.notes, published_at: e.published_at }
        : { kind: "current", version: e.version });
    else if (e.type === "progress")
      setState((s) => s.kind === "available" || s.kind === "downloading"
        ? { kind: "downloading", version: s.version, notes: s.notes, published_at: s.published_at, percent: e.percent }
        : s);
    else if (e.type === "ready") setState({ kind: "ready", version: e.version });
    else if (e.type === "permission")
      setState((s) => ({ kind: "permission", version: "version" in s ? s.version : "" }));
    else setState({ kind: "error", message: e.message });
  }), []);
  if (!canUpdate())
    return (
      <section className="section-card stack">
        <h2 className="section-label">Versão do Lumna</h2>
        <p className="dim">Você está na versão <b>{installed.version}</b>. A atualização de dentro do app é do Android por enquanto; no computador, as novas versões saem nas releases do projeto, em github.com/dekilled/Emma/releases.</p>
      </section>
    );
  const busy = state.kind === "checking" || state.kind === "downloading";
  return (
    <section className="section-card stack">
      <h2 className="section-label">Versão do Lumna</h2>
      <p className="dim">Você está na versão <b>{installed.version}</b>. As novas versões vêm das releases oficiais do projeto, sempre com a mesma assinatura, e só instalam depois do seu toque.</p>
      {state.kind === "current" && (
        <p className="form-ok" role="status"><CheckCircle2 /> Você já está na versão mais nova ({state.version}).</p>
      )}
      {(state.kind === "available" || state.kind === "downloading") && (
        <div className="update-new">
          <b>Versão {state.version} disponível</b>
          {state.notes && <p className="dim">{state.notes}</p>}
          {state.published_at && <small className="dim">Publicada em {new Date(state.published_at).toLocaleDateString("pt-BR")}</small>}
        </div>
      )}
      {state.kind === "downloading" && (
        <div className="update-progress" role="progressbar" aria-valuenow={state.percent} aria-valuemin={0} aria-valuemax={100} aria-label="Baixando a atualização">
          <i style={{ width: `${state.percent}%` }} />
          <span>Baixando… {state.percent}%</span>
        </div>
      )}
      {state.kind === "ready" && (
        <p className="form-ok" role="status"><CheckCircle2 /> Versão {state.version} baixada e conferida. É só instalar.</p>
      )}
      {state.kind === "permission" && (
        <p className="dim" role="status">O Android precisa da sua permissão para o Lumna instalar a atualização. Libere na tela que abriu, volte aqui e toque em Instalar de novo.</p>
      )}
      {state.kind === "error" && <p className="form-error" role="alert">{state.message}</p>}
      <div className="buttons start">
        {(state.kind === "idle" || state.kind === "current" || state.kind === "error") && (
          <button className="primary" disabled={busy} onClick={() => { setState({ kind: "checking" }); checkUpdate(); }}>
            <RefreshCw /> {state.kind === "error" ? "Tentar de novo" : "Verificar atualização"}
          </button>
        )}
        {state.kind === "checking" && <button className="primary" disabled><RefreshCw /> Verificando…</button>}
        {state.kind === "available" && (
          <button className="primary" onClick={() => { setState({ ...state, kind: "downloading", percent: 0 }); downloadUpdate(); }}>
            <Download /> Baixar a versão {state.version}
          </button>
        )}
        {state.kind === "downloading" && <button className="primary" disabled><Download /> Baixando…</button>}
        {(state.kind === "ready" || state.kind === "permission") && (
          <button className="primary" onClick={installUpdate}><Download /> Instalar agora</button>
        )}
      </div>
    </section>
  );
}

function General() {
  const [items, setItems] = useState<MemoryItem[]>();
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const load = () => call<MemoryItem[]>("general_memory").then(setItems, (e) => setError(String(e)));
  useEffect(() => { load(); }, []);
  const run = (f: Promise<unknown>) => f.then(load).catch((e) => setError(String(e)));
  return (
    <>
      <p className="dim">Vale em todas as conversas, inclusive novas. A Emma guarda o que você conta para ela, menos no Code e nos projetos de memória fechada.</p>
      <form className="section-card add-row" style={{ marginTop: 0 }} onSubmit={(e) => { e.preventDefault(); if (text.trim()) { run(call("memory_item_save", { item: { id: "", project_id: "geral", text: text.trim(), done: false } })); setText(""); } }}>
        <input value={text} onChange={(e) => setText(e.target.value)} placeholder="Algo para ela lembrar sempre" aria-label="Nova lembrança" />
        <button className="primary" aria-label="Guardar lembrança"><Plus /></button>
      </form>
      {error && <p className="form-error" role="alert">{error}</p>}
      <ul className="plain">
        {items?.map((i) => <li key={i.id} className="check memory-row"><span className="grow">{i.text}</span><button className="icon quiet" aria-label={`Esquecer ${i.text}`} onClick={() => run(call("delete", { table: "memory_items", id: i.id }))}><Trash2 /></button></li>)}
      </ul>
      {items && !items.length && <div className="empty-note"><Brain /><b>Nada guardado ainda</b><span>Escreva acima o que a Emma deve lembrar sempre.</span></div>}
    </>
  );
}

/** Serviços que só têm voz: não respondem no chat nem têm modelos com preço. */
const VOICES: Record<string, { name: string; base_url: string }> = {
  elevenlabs: { name: "ElevenLabs", base_url: "https://api.elevenlabs.io" },
  fish: { name: "Fish Audio", base_url: "https://api.fish.audio" },
};

function VoiceForm({ boot, reload }: { boot: Boot; reload: () => Promise<void> }) {
  const [v, setV] = useState(() => { const { provider_id, hear_id, hear, speak, voice } = boot.voice; return { provider_id, hear_id, hear, speak, voice }; });
  const [mine, setMine] = useState<{ id: string; name: string }[]>();
  const [missed, setMissed] = useState("");
  const [testing, setTesting] = useState(false);
  const { run, note } = useSave(reload);
  const { using, listening, now, can_speak } = boot.voice;
  const services = boot.providers.filter((p) => p.kind !== "anthropic");
  const own = !!VOICES[services.find((p) => p.id === v.provider_id)?.kind ?? ""];
  useEffect(() => {
    setMine(undefined);
    setMissed("");
    if (!own) return;
    let live = true;
    call<{ id: string; name: string }[]>("voice_list", { provider_id: v.provider_id }).then((l) => live && setMine(l), (e) => live && setMissed(String(e)));
    return () => { live = false; };
  }, [v.provider_id, own]);
  const same = v.provider_id === boot.voice.provider_id && v.hear_id === boot.voice.hear_id;
  const inp = (k: "hear" | "speak" | "voice", label: string, hint?: string) => (
    <Field label={label} hint={hint}><input value={v[k]} placeholder={same && !boot.voice[k] ? now[k] : ""} onChange={(e) => setV({ ...v, [k]: e.target.value })} /></Field>
  );
  return (
    <form className="section-card stack" onSubmit={(e) => { e.preventDefault(); run(() => call("voice_save", v)); }}>
      <h2 className="section-label">Voz da Emma</h2>
      <p className="dim">{using ? `${using.name} fala${listening && listening.id !== using.id ? ` e ${listening.name} ouve` : " e ouve"}. ` : "Cadastre ElevenLabs, Fish Audio, Venice, Gemini ou OpenAI em Modelos e chaves. "}O áudio que você grava vai para o serviço virar texto e não fica guardado no aparelho. O gasto com voz aparece só na conta do serviço, não na soma do app.</p>
      <div className="grid">
        <Field label="Quem fala">
          <select value={v.provider_id} onChange={(e) => setV({ ...v, provider_id: e.target.value, speak: "", voice: "" })}>
            <option value="">Escolher sozinho</option>
            {services.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </Field>
        <Field label="Quem ouve">
          <select value={v.hear_id} onChange={(e) => setV({ ...v, hear_id: e.target.value, hear: "" })}>
            <option value="">O mesmo que fala</option>
            {services.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </select>
        </Field>
      </div>
      {inp("voice", "Voz", own ? "Escolha uma das suas abaixo, ou cole o código dela." : undefined)}
      {own && (missed ? <p className="form-error" role="alert">{missed}</p>
        : !mine ? <p className="dim" role="status">Buscando suas vozes</p>
        : mine.length ? <div className="chips" role="radiogroup" aria-label="Suas vozes">{mine.map((m) => <button type="button" key={m.id} role="radio" aria-checked={m.id === v.voice} onClick={() => setV({ ...v, voice: m.id })}>{m.name}</button>)}</div>
        : <p className="dim">Nenhuma voz salva nesta conta. Crie a voz no site do serviço e volte aqui.</p>)}
      <div className="grid">
        {inp("speak", "Modelo que fala", "Vazio usa o padrão do serviço")}
        {inp("hear", "Modelo que ouve", "Vazio usa o padrão do serviço")}
      </div>
      {note}
      <div className="buttons">
        <button type="button" disabled={!can_speak || testing} onClick={() => { wake(); setTesting(true); run(() => say("teste", "Oi! Eu sou a Emma. É assim que eu falo com você.")).finally(() => setTesting(false)); }}><Play /> Ouvir a voz salva</button>
        <button className="primary">Salvar voz</button>
      </div>
    </form>
  );
}

function Limits({ boot, reload }: { boot: Boot; reload: () => Promise<void> }) {
  const [limit, setLimit] = useState(String(boot.task_limit_usd));
  const [idle, setIdle] = useState(String(boot.idle_secs));
  const { run, note } = useSave(reload);
  const presets = (values: string[], value: string, set: (v: string) => void, label: string) => (
    <div className="chips" role="radiogroup" aria-label={label}>
      {values.map((v) => <button type="button" key={v} role="radio" aria-checked={value === v} onClick={() => set(v)}>{v}</button>)}
    </div>
  );
  return (
    <form className="stack" onSubmit={(e) => { e.preventDefault(); run(() => call("settings_save", { task_limit_usd: num(limit), idle_secs: num(idle) })); }}>
      <p className="dim">Os freios da Emma: quanto ela pode gastar num trabalho só e quanto tempo espera antes de tentar de novo.</p>
      <div className="limit-grid">
        <section className="section-card limit-card">
          <h2 className="section-label">Gasto por trabalho</h2>
          <div className="big-input"><span className="unit">US$</span><input aria-label="Gasto por trabalho em dólares" inputMode="decimal" value={limit} onChange={(e) => setLimit(e.target.value)} /></div>
          {presets(["1", "2", "5", "10"], limit, setLimit, "Valores rápidos de gasto")}
          <small>Ao chegar perto, a Emma pausa e pergunta.</small>
        </section>
        <section className="section-card limit-card">
          <h2 className="section-label">Espera sem resposta</h2>
          <div className="big-input"><input aria-label="Espera sem resposta em segundos" inputMode="numeric" value={idle} onChange={(e) => setIdle(e.target.value)} /><span className="unit">segundos</span></div>
          {presets(["60", "90", "180", "300"], idle, setIdle, "Valores rápidos de espera")}
          <small>Depois disso, tenta de novo e avisa.</small>
        </section>
      </div>
      {note}
      <div className="buttons"><button className="primary">Salvar limites</button></div>
    </form>
  );
}

const num = (s: string) => Number(s.replace(",", "."));

function ProviderCard({ p, boot, reload, onAsk, active }: { p: Provider; boot: Boot; reload: () => Promise<void>; onAsk: Ask; active?: boolean }) {
  const [v, setV] = useState(p);
  const [key, setKey] = useState("");
  const [model, setModel] = useState<Model>();
  const [test, setTest] = useState<{ busy?: boolean; ok?: string; error?: string }>({});
  const { run, note } = useSave(reload);
  async function testar() {
    setTest({ busy: true });
    try {
      const { has_key: _, ...provider } = v;
      const r = await call<{ message: string }>("provider_test", { provider, key });
      setTest({ ok: r.message });
    } catch (e) {
      setTest({ error: String(e) });
    }
  }
  const models = boot.models.filter((m) => m.provider_id === p.id);
  async function submit(e: FormEvent) {
    e.preventDefault();
    const { has_key: _, ...provider } = v;
    if (await run(() => call("provider_save", { provider, key }))) setKey("");
  }
  return (
    <div className="block stack provider-card" data-active={!!active}>
      <div className="section-head">
        <span className="avatar" aria-hidden>{(v.name || "?").trim().charAt(0).toUpperCase() || "?"}</span>
        <span className="grow"><b>{v.name || "Novo provedor"}</b><small>{v.kind === "anthropic" ? "Anthropic" : VOICES[v.kind] ? `${VOICES[v.kind].name} (só voz)` : "Compatível com OpenAI"}</small></span>
        {active && <span className="status-chip active-chip"><i />Em uso</span>}
        <span className="status-chip" data-on={!!p.has_key}><i />{p.has_key ? "Chave guardada" : "Sem chave"}</span>
      </div>
      <form className="stack" onSubmit={submit}>
        <h3 className="section-label">Conexão</h3>
        <div className="grid">
          <Field label="Nome"><input value={v.name} placeholder="Venice, OpenRouter, Ollama" onChange={(e) => setV({ ...v, name: e.target.value })} /></Field>
          <Field label="Tipo">
            <select value={v.kind} onChange={(e) => setV({ ...v, kind: e.target.value, ...VOICES[e.target.value], ...(e.target.value === "anthropic" && (!v.base_url.trim() || v.base_url.trim() === "https://") ? { base_url: "https://api.anthropic.com" } : {}) })}>
              <option value="anthropic">Anthropic</option>
              <option value="openai">Compatível com OpenAI</option>
              {Object.entries(VOICES).map(([k, s]) => <option key={k} value={k}>{s.name} (só voz)</option>)}
            </select>
          </Field>
        </div>
        <Field label="Endereço da API" hint={v.kind === "openai" ? "Até antes de /chat/completions, em geral terminando em /v1." : v.kind === "anthropic" ? "Use https://api.anthropic.com. Se colar com /v1 no fim, o app ajusta sozinho." : undefined}>
          <input inputMode="url" value={v.base_url} onChange={(e) => setV({ ...v, base_url: e.target.value })} />
        </Field>
        <Field label="Chave de API" hint={v.kind === "elevenlabs" ? "Ao criar a chave, libere Texto para fala, Fala para texto e a leitura de Vozes." : undefined}><input type="password" autoComplete="off" value={key} placeholder={p.has_key ? "Guardada. Digite para trocar" : "Cole a chave aqui"} onChange={(e) => setKey(e.target.value)} /></Field>
        {note}
        {test.ok && <p className="form-ok" role="status">{test.ok}</p>}
        {test.error && <p className="form-error" role="alert">{test.error}</p>}
        <div className="buttons">
          {!VOICES[v.kind] && <button type="button" onClick={testar} disabled={test.busy}>{test.busy ? "Testando..." : "Testar conexão"}</button>}
          {p.id && <button type="button" className="danger" onClick={() => onAsk({ text: `Remover ${p.name} e apagar a chave deste aparelho?`, yes: "Remover provedor", run: () => run(() => call("delete", { table: "providers", id: p.id })) })}>Remover</button>}
          <button className="primary">Salvar provedor</button>
        </div>
      </form>
      {p.id && !VOICES[p.kind] && (
        <div className="models">
          <h3 className="section-label">Modelos · preço por milhão</h3>
          {models.map((m) => model?.id === m.id ? null : (
            <button key={m.id} className="model-row" data-active={m.id === boot.emma.model_id} onClick={() => setModel(m)}>
              <span className="grow"><b>{m.name}</b>
                <small className="model-tags">{m.id === boot.emma.model_id && <span className="tag on">modelo da Emma</span>}{m.reasoning && <span className="tag">raciocínio</span>}<span className="tag">até {m.max_output.toLocaleString("pt-BR")} tokens</span></small>
              </span>
              <span className="price">US$ {m.price_in} entrada<br />US$ {m.price_out} saída</span>
            </button>
          ))}
          {model ? <ModelForm key={model.id} m={model} reload={reload} onDone={() => setModel(undefined)} /> : (
            <button className="add-dashed" onClick={() => setModel({ id: "", provider_id: p.id, name: "", price_in: 0, price_out: 0, price_cache_read: 0, price_cache_write: 0, max_output: 8000, reasoning: false })}><Plus /> Modelo</button>
          )}
        </div>
      )}
    </div>
  );
}

function ModelForm({ m, reload, onDone }: { m: Model; reload: () => Promise<void>; onDone: () => void }) {
  const [name, setName] = useState(m.name);
  const [reasoning, setReasoning] = useState(m.reasoning);
  const blank = !m.id;
  const [n, setN] = useState({
    price_in: blank ? "" : String(m.price_in), price_out: blank ? "" : String(m.price_out),
    price_cache_read: blank ? "" : String(m.price_cache_read), price_cache_write: blank ? "" : String(m.price_cache_write), max_output: String(m.max_output),
  });
  const { run, note } = useSave(reload);
  const [missing, setMissing] = useState(false);
  const inp = (k: keyof typeof n, label: string, hint?: string) => (
    <Field label={label} hint={hint}><input inputMode="decimal" value={n[k]} onChange={(e) => setN({ ...n, [k]: e.target.value })} /></Field>
  );
  async function submit(e: FormEvent) {
    e.preventDefault();
    // Sem preço o limite de gasto não funciona, então ele não pode ficar em branco sem querer.
    if (!n.price_in.trim() || !n.price_out.trim()) return setMissing(true);
    setMissing(false);
    const or = (s: string, d: string) => num(s.trim() ? s : d);
    const model = {
      ...m, name, reasoning, price_in: num(n.price_in), price_out: num(n.price_out),
      price_cache_read: or(n.price_cache_read, n.price_in), price_cache_write: or(n.price_cache_write, n.price_in), max_output: Math.round(num(n.max_output)),
    };
    if (await run(() => call("model_save", { model }))) onDone();
  }
  return (
    <form className="stack inset" onSubmit={submit}>
      <Field label="Identificador do modelo"><input autoFocus value={name} onChange={(e) => setName(e.target.value)} /></Field>
      <div className="grid">
        {inp("price_in", "Entrada (US$ por milhão)", "0 se for gratuito")}
        {inp("price_out", "Saída (US$ por milhão)")}
        {inp("price_cache_read", "Leitura de cache", "Vazio usa o preço de entrada")}
        {inp("price_cache_write", "Escrita de cache", "Vazio usa o preço de entrada")}
        {inp("max_output", "Máximo de saída (tokens)")}
      </div>
      <label className="tick"><input type="checkbox" checked={reasoning} onChange={(e) => setReasoning(e.target.checked)} /> Aceita controle de esforço de raciocínio</label>
      {missing && <p className="form-error" role="alert">Preencha os preços de entrada e saída. Eles fazem o limite de gasto funcionar.</p>}
      {note}
      <div className="buttons">
        {m.id && <button type="button" className="danger" onClick={() => run(() => call("delete", { table: "models", id: m.id })).then((ok) => ok && onDone())}>Remover</button>}
        <button type="button" onClick={onDone}>Cancelar</button>
        <button className="primary">Salvar modelo</button>
      </div>
    </form>
  );
}

const EFFORTS = [["low", "Baixo"], ["medium", "Médio"], ["high", "Alto"]];

function Advanced({ boot, model, effort, onChange, own }: { boot: Boot; model: string; effort: string; onChange: (model: string, effort: string) => void; own?: boolean }) {
  return (
    <details className="advanced">
      <summary>Avançado</summary>
      <div className="grid">
        <Field label="Modelo">
          <select value={model} onChange={(e) => onChange(e.target.value, effort)}>
            <option value="">{own ? "O mesmo da Emma" : "Escolha"}</option>
            {boot.models.map((m) => <option key={m.id} value={m.id}>{m.name} ({boot.providers.find((x) => x.id === m.provider_id)?.name})</option>)}
          </select>
        </Field>
        <Field label="Nível de esforço" hint={own ? undefined : "Vale para os trabalhos. Na conversa ela responde rápido."}>
          <select value={effort} onChange={(e) => onChange(model, e.target.value)}>
            {own && <option value="">O mesmo da Emma</option>}
            {EFFORTS.map(([k, n]) => <option key={k} value={k}>{n}</option>)}
          </select>
        </Field>
      </div>
    </details>
  );
}

function Personality({ boot, reload, onAsk }: { boot: Boot; reload: () => Promise<void>; onAsk: Ask }) {
  const [v, setV] = useState({ ...boot.emma, effort: boot.emma.effort || "high" });
  const [adding, setAdding] = useState(false);
  const { run, note } = useSave(reload);
  return (
    <>
      <form className="block stack" onSubmit={(e) => { e.preventDefault(); run(() => call("emma_save", v)); }}>
        <div className="section-head">
          <span className="avatar" aria-hidden><Sparkles /></span>
          <span className="grow"><b>Emma</b><small>O jeito dela em todo lugar</small></span>
        </div>
        <Field label="Personalidade" hint="Você escreve uma vez só."><textarea rows={7} value={v.personality} onChange={(e) => setV({ ...v, personality: e.target.value })} /></Field>
        <Advanced boot={boot} model={v.model_id} effort={v.effort} onChange={(model_id, effort) => setV({ ...v, model_id, effort })} />
        {note}
        <div className="buttons"><button className="primary">Salvar personalidade</button></div>
      </form>
      <div className="stack" style={{ gap: 6 }}>
        <h2 className="section-label">Especialidades</h2>
        <p className="dim">O que ela sabe fazer a mais. Você escolhe uma embaixo da mensagem, e ela se soma à personalidade.</p>
      </div>
      {boot.profiles.map((p) => <SkillCard key={p.id} p={p} boot={boot} reload={reload} onAsk={onAsk} />)}
      {adding ? <SkillCard p={{ id: "", key: "", name: "", persona: "", model_id: null, effort: "" }} boot={boot} reload={async () => { await reload(); setAdding(false); }} onAsk={onAsk} onCancel={() => setAdding(false)} />
        : <button className="add-dashed" onClick={() => setAdding(true)}><Plus /> Nova especialidade</button>}
    </>
  );
}

function SkillCard({ p, boot, reload, onAsk, onCancel }: { p: Profile; boot: Boot; reload: () => Promise<void>; onAsk: Ask; onCancel?: () => void }) {
  const [v, setV] = useState(p);
  const { run, note } = useSave(reload);
  const form = (
    <form className="stack" onSubmit={(e) => { e.preventDefault(); run(() => call("profile_save", { profile: v })); }}>
      <Field label="Nome"><input value={v.name} placeholder="Roteirista, professora, nutricionista" onChange={(e) => setV({ ...v, name: e.target.value })} /></Field>
      <Field label="O que ela faz nessa especialidade"><textarea rows={4} value={v.persona} onChange={(e) => setV({ ...v, persona: e.target.value })} /></Field>
      <Advanced own boot={boot} model={v.model_id ?? ""} effort={v.effort} onChange={(m, effort) => setV({ ...v, model_id: m || null, effort })} />
      {note}
      <div className="buttons">
        {onCancel && <button type="button" onClick={onCancel}>Cancelar</button>}
        {p.id && boot.profiles.length > 1 && <button type="button" className="danger" onClick={() => onAsk({ text: `Remover a especialidade ${p.name}? As conversas continuam, com a primeira especialidade da lista.`, yes: "Remover especialidade", run: () => run(() => call("delete", { table: "profiles", id: p.id })) })}>Remover</button>}
        <button className="primary">Salvar especialidade</button>
      </div>
    </form>
  );
  // Recolhidas, para a lista caber na tela; a nova já nasce aberta.
  if (!p.id) return <div className="block">{form}</div>;
  return <details className="block skill"><summary><span className="grow"><b>{p.name}</b><small>{p.key === "chat" ? "Automática: conversa com você e escolhe a dos trabalhos" : p.persona || "Sem instruções ainda"}</small></span><ChevronDown /></summary>{form}</details>;
}

/** Um XML com tudo: personalidade, especialidades, modelos, voz, limites e provedores. */
function ImportEmma({ reload }: { reload: () => Promise<void> }) {
  const [state, setState] = useState<{ error?: string; ok?: string }>({});
  const run = async (f: () => Promise<string | undefined>) => {
    try {
      const ok = await f();
      if (ok) setState({ ok });
    } catch (e) {
      setState({ error: String(e) });
    }
  };
  const importar = () => run(async () => {
    const f = await open(isAndroid ? {} : { filters: [{ name: "Configuração da Emma", extensions: ["xml"] }] });
    if (!f) return;
    const { done, missing } = await call<{ done: string[]; missing: string[] }>("emma_import", { text: new TextDecoder().decode(await readFile(f)) });
    await reload();
    return `Importado: ${done.join(", ")}.` + (missing.length ? ` Ainda falta ${missing.join(", ")}.` : "");
  });
  const salvar = () => run(async () => {
    const to = await save({ defaultPath: "emma.xml", filters: [{ name: "XML", extensions: ["xml"] }] });
    if (!to) return;
    await writeFile(to, new TextEncoder().encode(await call<string>("emma_export")));
    return "Arquivo salvo, sem as suas chaves.";
  });
  return (
    <section className="section-card secondary-card stack">
      <h2 className="section-label">Arquivo XML</h2>
      <p className="dim">Configure tudo de uma vez por um arquivo XML. Salve o atual, edite e importe de volta. O que não estiver no arquivo fica como está.</p>
      <div className="inline wrap">
        <button type="button" onClick={importar}><FileUp /> Importar XML</button>
        <button type="button" className="quiet" onClick={salvar}><FileDown /> Salvar XML atual</button>
      </div>
      {state.error && <p className="form-error" role="alert">{state.error}</p>}
      {state.ok && <p className="form-ok" role="status">{state.ok}</p>}
    </section>
  );
}

const MOVE = { projeto: "Passar para o Code", code: "Passar para Projetos", chat: "" };

/** O que dá para fazer com um projeto sem abrir ele. */
export function ProjectMenu({ project, onClose, onOpen, onMove, onEdit, onDelete }: { project: Project; onClose: () => void; onOpen: () => void; onMove: () => void; onEdit: () => void; onDelete: () => void }) {
  return (
    <Sheet title={project.name} onClose={onClose}>
      <div className="menu">
        <button onClick={onOpen}><FolderOpen /> Abrir</button>
        <button onClick={onMove}><ArrowRightLeft /> {MOVE[project.kind]}</button>
        <button onClick={onEdit}><Pencil /> Nome e instruções</button>
        <button onClick={onDelete}><Trash2 /> Tirar da lista</button>
      </div>
    </Sheet>
  );
}

export function ProjectForm({ project, kind, onSaved, onClose, onDelete, onMove }: { project?: Project; kind: Project["kind"]; onSaved: (p: Project) => Promise<void>; onClose: () => void; onDelete?: () => void; onMove?: () => void }) {
  const [name, setName] = useState(project?.name ?? "");
  const [instructions, setInstructions] = useState(project?.instructions ?? "");
  const [closed, setClosed] = useState(project?.closed ?? false);
  const [error, setError] = useState("");
  const [origin, setOrigin] = useState<"zero" | "git" | "zip">("zero");
  const [cloneUrl, setCloneUrl] = useState("");
  const [cloneBranch, setCloneBranch] = useState("");
  const [cloneUser, setCloneUser] = useState("");
  const [cloneToken, setCloneToken] = useState("");
  const [cloning, setCloning] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    try {
      await onSaved(project
        ? await call<Project>("project_update", { id: project.id, name, instructions, closed })
        : await call<Project>("project_create", { name, instructions, closed, kind }));
    } catch (x) {
      setError(String(x));
    }
  }
  async function clonar() {
    setCloning(true);
    setError("");
    try {
      await onSaved(await call<Project>("git_clone", {
        name: name.trim(), url: cloneUrl.trim(), branch: cloneBranch.trim(),
        username: cloneUser.trim(), token: cloneToken, kind,
      }));
    } catch (x) {
      setError(String(x));
    } finally {
      setCloning(false);
    }
  }
  async function importar() {
    try {
      const f = await open({ filters: [{ name: "Zip", extensions: ["zip"] }] });
      if (!f) return;
      const base64 = toB64(await readFile(f));
      await onSaved(await call<Project>("project_import", { name: name.trim() || pickedName(f).replace(/\.zip$/i, ""), base64, kind }));
    } catch (x) {
      setError(String(x));
    }
  }
  const origins = [
    ["zero", Plus, "Criar do zero", "Pasta nova, pronta para a Emma trabalhar"],
    ["git", GitBranch, "Clonar um repositório Git", "HTTPS, ramo e token no cofre do aparelho"],
    ["zip", FileUp, "Importar um zip", "Descompacta dentro do projeto"],
  ] as const;
  return (
    <Sheet title={project ? "Projeto" : kind === "code" ? "Novo projeto do Code" : "Novo projeto"} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        {!project && (
          <>
            <h2 className="section-label">De onde ele nasce?</h2>
            <div className="choices" role="radiogroup" aria-label="Origem do projeto">
              {origins.map(([key, Icon, title, hint]) => (
                <button type="button" key={key} className="choice" role="radio" aria-checked={origin === key} onClick={() => setOrigin(key)}>
                  <span className="avatar" aria-hidden><Icon /></span>
                  <span className="grow"><b>{title}</b><small>{hint}</small></span>
                  <span className="radio" aria-hidden />
                </button>
              ))}
            </div>
          </>
        )}
        <Field label="Nome" hint={!project && origin !== "zero" ? "Pode ficar vazio: uso o nome do repositório ou do arquivo." : undefined}>
          <input autoFocus value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        {(project || origin === "zero") && (
          <>
            <Field label="Instruções" hint="Entram em todas as conversas deste projeto."><textarea rows={6} value={instructions} onChange={(e) => setInstructions(e.target.value)} /></Field>
            <label className="tick"><input type="checkbox" checked={closed} onChange={(e) => setClosed(e.target.checked)} /> As memórias deste projeto não saem daqui</label>
          </>
        )}
        {project && <p className="dim path trunc" title={project.folder}>{project.folder}</p>}
        {!project && origin === "git" && (
          <div className="section-card stack">
            <h3 className="section-label">Repositório</h3>
            <Field label="Endereço HTTPS" hint="Exemplo: https://github.com/voce/projeto.git">
              <input value={cloneUrl} onChange={(e) => setCloneUrl(e.target.value)} inputMode="url" autoCapitalize="none" autoCorrect="off" />
            </Field>
            <div className="grid">
              <Field label="Ramo" hint="Vazio usa o ramo principal.">
                <input value={cloneBranch} onChange={(e) => setCloneBranch(e.target.value)} autoCapitalize="none" autoCorrect="off" placeholder="main" />
              </Field>
              <Field label="Usuário" hint="No GitHub pode deixar vazio.">
                <input value={cloneUser} onChange={(e) => setCloneUser(e.target.value)} autoCapitalize="none" autoCorrect="off" />
              </Field>
            </div>
            <Field label="Token de acesso" hint="Só para repositório privado. Fica no cofre do aparelho.">
              <input type="password" value={cloneToken} onChange={(e) => setCloneToken(e.target.value)} autoCapitalize="none" autoCorrect="off" autoComplete="off" />
            </Field>
          </div>
        )}
        {!project && origin === "zip" && (
          <p className="dim">Escolha o arquivo .zip e ele vira um projeto com tudo dentro. Se o nome acima ficar vazio, uso o nome do arquivo.</p>
        )}
        {error && <p className="form-error" role="alert">{error}</p>}
        <div className="buttons">
          {onMove && <button type="button" onClick={onMove}><ArrowRightLeft /> {MOVE[project!.kind]}</button>}
          {onDelete && <button type="button" className="danger" onClick={onDelete}>Tirar da lista</button>}
          {!project && origin === "git" ? (
            <button type="button" className="primary" disabled={cloning || !cloneUrl.trim()} onClick={clonar}><GitBranch /> {cloning ? "Clonando" : "Clonar repositório"}</button>
          ) : !project && origin === "zip" ? (
            <button type="button" className="primary" onClick={importar}><FileUp /> Escolher zip e importar</button>
          ) : (
            <button className="primary" disabled={!name.trim()}>{project ? "Salvar projeto" : "Criar projeto"}</button>
          )}
        </div>
      </form>
    </Sheet>
  );
}

/** Vincular uma pasta que já existe é sempre escolha da pessoa, nunca da Emma. */
export function LinkWorkspace({ kind, onSaved, onClose }: { kind: Project["kind"]; onSaved: (p: Project) => Promise<void>; onClose: () => void }) {
  const [all, setAll] = useState<{ root: string; loose: { name: string; path: string }[] }>();
  const [error, setError] = useState("");
  useEffect(() => { call<NonNullable<typeof all>>("workspaces").then(setAll, (e) => setError(String(e))); }, []);
  const link = (path: string) =>
    call<Project>("project_create", { name: pickedName(path), folder: path, kind }).then(onSaved).catch((e) => setError(String(e)));
  return (
    <Sheet title="Usar uma pasta que já existe" onClose={onClose}>
      <div className="stack">
        <p className="dim">A pasta vira um projeto no lugar onde está, e a Emma passa a trabalhar nela. Se já foi projeto do Lumna, volta com memória e conversas.</p>
        <ul className="plain tiles">
          {all?.loose.map((d) => <li key={d.path} className="tile"><button className="open" onClick={() => link(d.path)}><Folder /><span className="grow"><b>{d.name}</b><small className="path">{d.path}</small></span></button></li>)}
        </ul>
        {all && !all.loose.length && <p className="dim path">Nenhuma pasta solta em {all.root}. Coloque uma ali e ela aparece aqui.</p>}
        {!isAndroid && <button onClick={async () => { const d = await open({ directory: true }); if (d) link(d); }}>Escolher outra pasta</button>}
        {error && <p className="form-error" role="alert">{error}</p>}
      </div>
    </Sheet>
  );
}
