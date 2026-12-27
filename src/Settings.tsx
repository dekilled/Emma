import { open, save } from "@tauri-apps/plugin-dialog";
import { readFile, writeFile } from "@tauri-apps/plugin-fs";
import { FileDown, FileUp, Plus } from "lucide-react";
import { FormEvent, useState } from "react";
import { Boot, call, isAndroid, Model, Profile, Project, Provider } from "./api";
import { pickedName, toB64 } from "./Files";
import { Field, Sheet } from "./ui";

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

export function Settings({ boot, reload, onClose, onAsk }: { boot: Boot; reload: () => Promise<void>; onClose: () => void; onAsk: Ask }) {
  const [adding, setAdding] = useState(false);
  const [round, setRound] = useState(0);
  return (
    <Sheet title="Configurações" onClose={onClose}>
      <section>
        <h2>Provedores e chaves</h2>
        <p className={boot.vault.persistent ? "dim" : "note warn"}>{boot.vault.text}</p>
        <p className="dim">Importe de um arquivo .md ou .xml com nome, provedor e chave, ou preencha abaixo.</p>
        <ImportProvider reload={async () => { await reload(); setRound((n) => n + 1); }} />
        {boot.providers.map((p) => <ProviderCard key={p.id + round} p={p} boot={boot} reload={reload} onAsk={onAsk} />)}
        {adding ? (
          <ProviderCard p={{ id: "", name: "", kind: "openai", base_url: "https://" }} boot={boot} reload={async () => { await reload(); setAdding(false); }} onAsk={onAsk} />
        ) : (
          <button onClick={() => setAdding(true)}><Plus /> Outro provedor</button>
        )}
      </section>
      <section>
        <h2>Perfis</h2>
        <p className="dim">O perfil muda a voz, o modelo e o esforço. Todos conversam, escrevem arquivos e atualizam a memória.</p>
        {boot.profiles.map((p) => <ProfileCard key={p.id} p={p} boot={boot} reload={reload} />)}
      </section>
      <Limits boot={boot} reload={reload} />
    </Sheet>
  );
}

function Limits({ boot, reload }: { boot: Boot; reload: () => Promise<void> }) {
  const [limit, setLimit] = useState(String(boot.task_limit_usd));
  const [idle, setIdle] = useState(String(boot.idle_secs));
  const { run, note } = useSave(reload);
  return (
    <section>
      <h2>Limites</h2>
      <form className="stack" onSubmit={(e) => { e.preventDefault(); run(() => call("settings_save", { task_limit_usd: num(limit), idle_secs: num(idle) })); }}>
        <div className="grid">
          <Field label="Gasto por tarefa (US$)" hint="Ao chegar perto, a Emma pausa e pergunta."><input inputMode="decimal" value={limit} onChange={(e) => setLimit(e.target.value)} /></Field>
          <Field label="Espera sem resposta (segundos)" hint="Depois disso, tenta de novo e avisa."><input inputMode="numeric" value={idle} onChange={(e) => setIdle(e.target.value)} /></Field>
        </div>
        {note}
        <div className="buttons"><button className="primary">Salvar limites</button></div>
      </form>
    </section>
  );
}

const num = (s: string) => Number(s.replace(",", "."));

function ProviderCard({ p, boot, reload, onAsk }: { p: Provider; boot: Boot; reload: () => Promise<void>; onAsk: Ask }) {
  const [v, setV] = useState(p);
  const [key, setKey] = useState("");
  const [model, setModel] = useState<Model>();
  const { run, note } = useSave(reload);
  const models = boot.models.filter((m) => m.provider_id === p.id);
  async function submit(e: FormEvent) {
    e.preventDefault();
    const { has_key: _, ...provider } = v;
    if (await run(() => call("provider_save", { provider, key }))) setKey("");
  }
  return (
    <div className="block">
      <form className="stack" onSubmit={submit}>
        <div className="grid">
          <Field label="Nome"><input value={v.name} placeholder="Venice, OpenRouter, Ollama" onChange={(e) => setV({ ...v, name: e.target.value })} /></Field>
          <Field label="Tipo">
            <select value={v.kind} onChange={(e) => setV({ ...v, kind: e.target.value })}>
              <option value="anthropic">Anthropic</option>
              <option value="openai">Compatível com OpenAI</option>
            </select>
          </Field>
        </div>
        <Field label="Endereço da API" hint={v.kind === "openai" ? "Até antes de /chat/completions, em geral terminando em /v1." : undefined}>
          <input inputMode="url" value={v.base_url} onChange={(e) => setV({ ...v, base_url: e.target.value })} />
        </Field>
        <Field label="Chave de API"><input type="password" autoComplete="off" value={key} placeholder={p.has_key ? "Guardada. Digite para trocar" : "Cole a chave aqui"} onChange={(e) => setKey(e.target.value)} /></Field>
        {note}
        <div className="buttons">
          {p.id && <button type="button" className="danger" onClick={() => onAsk({ text: `Remover ${p.name} e apagar a chave deste aparelho?`, yes: "Remover provedor", run: () => run(() => call("delete", { table: "providers", id: p.id })) })}>Remover</button>}
          <button className="primary">Salvar provedor</button>
        </div>
      </form>
      {p.id && (
        <div className="models">
          <h3>Modelos</h3>
          {models.map((m) => model?.id === m.id ? null : (
            <button key={m.id} className="row" onClick={() => setModel(m)}>{m.name} <small>US$ {m.price_in} entrada, US$ {m.price_out} saída, por milhão</small></button>
          ))}
          {model ? <ModelForm key={model.id} m={model} reload={reload} onDone={() => setModel(undefined)} /> : (
            <button onClick={() => setModel({ id: "", provider_id: p.id, name: "", price_in: 0, price_out: 0, price_cache_read: 0, price_cache_write: 0, max_output: 8000, reasoning: false })}><Plus /> Modelo</button>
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

function ProfileCard({ p, boot, reload }: { p: Profile; boot: Boot; reload: () => Promise<void> }) {
  const [v, setV] = useState(p);
  const { run, note } = useSave(reload);
  return (
    <form className="block stack" onSubmit={(e) => { e.preventDefault(); run(() => call("profile_save", { profile: v })); }}>
      <div className="grid">
        <Field label="Nome"><input value={v.name} onChange={(e) => setV({ ...v, name: e.target.value })} /></Field>
        <Field label="Modelo">
          <select value={v.model_id ?? ""} onChange={(e) => setV({ ...v, model_id: e.target.value || null })}>
            <option value="">Escolha</option>
            {boot.models.map((m) => <option key={m.id} value={m.id}>{m.name} ({boot.providers.find((x) => x.id === m.provider_id)?.name})</option>)}
          </select>
        </Field>
        <Field label="Esforço">
          <select value={v.effort} onChange={(e) => setV({ ...v, effort: e.target.value })}>
            <option value="low">Baixo</option><option value="medium">Médio</option><option value="high">Alto</option>
          </select>
        </Field>
      </div>
      <Field label="Personalidade"><textarea rows={5} value={v.persona} onChange={(e) => setV({ ...v, persona: e.target.value })} /></Field>
      {note}
      <div className="buttons"><button className="primary">Salvar perfil</button></div>
    </form>
  );
}

export function ProjectForm({ project, onSaved, onClose, onDelete }: { project?: Project; onSaved: (p: Project) => Promise<void>; onClose: () => void; onDelete?: () => void }) {
  const [name, setName] = useState(project?.name ?? "");
  const [instructions, setInstructions] = useState(project?.instructions ?? "");
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");
  async function submit(e: FormEvent) {
    e.preventDefault();
    try {
      await onSaved(project
        ? await call<Project>("project_update", { id: project.id, name, instructions })
        : await call<Project>("project_create", { name, instructions, folder }));
    } catch (x) {
      setError(String(x));
    }
  }
  async function importar() {
    try {
      const f = await open({ filters: [{ name: "Zip", extensions: ["zip"] }] });
      if (!f) return;
      const base64 = toB64(await readFile(f));
      await onSaved(await call<Project>("project_import", { name: name.trim() || pickedName(f).replace(/\.zip$/i, ""), base64 }));
    } catch (x) {
      setError(String(x));
    }
  }
  return (
    <Sheet title={project ? "Projeto" : "Novo projeto"} onClose={onClose}>
      <form className="stack" onSubmit={submit}>
        <Field label="Nome"><input autoFocus value={name} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label="Instruções" hint="Entram em todas as conversas deste projeto."><textarea rows={7} value={instructions} onChange={(e) => setInstructions(e.target.value)} /></Field>
        {project ? <p className="dim path">{project.folder}</p> : !isAndroid && (
          <Field label="Pasta" hint="Vazio cria uma pasta em Documentos/Lumna. Uma pasta que já foi projeto do Lumna volta com memória e conversas.">
            <div className="inline">
              <input value={folder} onChange={(e) => setFolder(e.target.value)} />
              <button type="button" onClick={async () => { const d = await open({ directory: true }); if (d) setFolder(d); }}>Escolher</button>
            </div>
          </Field>
        )}
        {error && <p className="form-error" role="alert">{error}</p>}
        <div className="buttons">
          {!project && <button type="button" onClick={importar}><FileUp /> Importar zip</button>}
          {onDelete && <button type="button" className="danger" onClick={onDelete}>Tirar da lista</button>}
          <button className="primary" disabled={!name.trim()}>{project ? "Salvar projeto" : "Criar projeto"}</button>
        </div>
      </form>
    </Sheet>
  );
}
