// Mesmo roteiro do Linux para Windows (WebView2) e Android (WebView), pela porta de depuração.
// Uso: node cdp.mjs criar|reabrir|reinstalado|aberto <http://127.0.0.1:9222 | android:pacote> http://endereco-do-modelo-simulado
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { _android, chromium } from "playwright-core";
import { aoVivo } from "./ao-vivo.mjs";

const [step, endpoint, model] = process.argv.slice(2);
const shots = process.env.SHOTS ?? "telas";
mkdirSync(shots, { recursive: true });

// Uma tela travada segura as chamadas do Playwright sem prazo; aqui o roteiro sempre termina e diz onde parou.
let at = "ligando na tela";
setTimeout(() => {
  console.log("sem resposta em:", at);
  process.exit(1);
}, 300000);

async function connect() {
  // O WebView do Android derruba a conexão de connectOverCDP: não aceita os comandos de navegador inteiro.
  if (endpoint.startsWith("android:")) {
    const [device] = await _android.devices();
    if (!device) throw new Error("nenhum aparelho no adb");
    return (await device.webView({ pkg: endpoint.slice(8) }, { timeout: 60000 })).page();
  }
  let browser;
  for (let i = 0; !browser; i++) {
    browser = await chromium.connectOverCDP(endpoint).catch((e) => {
      if (i > 60) throw e;
      return new Promise((r) => setTimeout(r, 1000));
    });
  }
  for (let i = 0; i < 60; i++) {
    const page = browser.contexts().flatMap((c) => c.pages()).find((p) => /tauri\.localhost/.test(p.url()));
    if (page) return page;
    await new Promise((r) => setTimeout(r, 1000));
  }
  throw new Error("tela do Lumna não encontrada");
}
const page = await connect();
page.setDefaultTimeout(60000);
at = "tela ligada";
console.log(at, page.url());
const shot = (n) => {
  at = `foto ${n}`;
  console.log(at);
  return page.screenshot({ path: `${shots}/${n}.png`, timeout: 15000 }).catch(() => {});
};
const send = async (t) => {
  await page.getByLabel("Mensagem", { exact: true }).fill(t);
  await page.getByLabel("Enviar").click();
};
const menu = async () => {
  const b = page.getByRole("button", { name: "Conversas", exact: true });
  if (await b.isVisible()) await b.click();
};

try {
  if (step === "criar") {
    await page.getByRole("button", { name: "Cadastrar chave" }).click();
    await page.getByLabel("Endereço da API").first().fill(model);
    await page.getByLabel("Chave de API").first().fill("sk-gui-teste");
    await page.getByRole("button", { name: "Salvar provedor" }).first().click();
    await page.getByText("Salvo", { exact: true }).waitFor();
    console.log("cofre:", await page.locator(".page-body p").first().innerText());
    if (await page.locator(".page-body .note.warn").count()) throw new Error("sem cofre do sistema");
    await shot("config");
    await page.getByLabel("Central", { exact: true }).click();
    await shot("central");
    // A tela de um plug-in roda de verdade: a ponte responde e o formulário envia.
    await page.locator(".central-open", { hasText: "Lembretes" }).click();
    const plugin = page.frameLocator(".plugin-frame");
    await plugin.locator("form input").first().fill("Regar as plantas");
    await plugin.locator("form input").nth(1).fill("2030-01-15T10:30");
    await plugin.locator("form button.primary").click();
    await plugin.getByText("Regar as plantas").first().waitFor();
    await shot("plugin");
    // Importar pelo Git numa conexão segura de verdade: no Android isto já derrubou o app inteiro.
    const files = await page.evaluate(async () => {
      const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke("lumna", { cmd, args });
      const p = await call("git_clone", { url: "https://github.com/octocat/Hello-World", kind: "projeto" });
      const n = (await call("project_open", { id: p.id })).files.length;
      await call("project_delete", { id: p.id });
      return n;
    });
    if (!files) throw new Error("o repositório veio vazio");
    console.log("importar do git: ok");
    at = "chat de voz ao vivo";
    await aoVivo(page, model);
    await page.getByLabel("Central", { exact: true }).click();
    await page.getByRole("button", { name: "Projetos", exact: true }).click();
    await page.getByRole("button", { name: "Novo projeto" }).click();
    await page.getByLabel("Nome", { exact: true }).fill("O Farol");
    await page.getByRole("button", { name: "Criar projeto" }).click();
    await page.locator(".title strong", { hasText: "O Farol" }).waitFor();
    await send("manda ver no cap 1");
    await page.getByText("pode ir falando comigo").waitFor();
    await page.locator(".work .working").waitFor();
    await page.getByText("O próximo é a chegada ao farol").waitFor();
    await page.locator(".working").waitFor({ state: "detached" });
    // As ações ficam recolhidas; tocar mostra o que o app conferiu.
    await page.getByText("ações conferidas").click();
    await page.getByText("conferido no disco").waitFor();
    await shot("chat");
    await page.getByLabel("Memória e arquivos").click();
    await page.getByRole("tab", { name: "Fichas" }).click();
    await page.getByRole("radio", { name: "O Farol" }).waitFor();
    await shot("fichas");
    await page.getByRole("tab", { name: "Arquivos" }).click();
    await page.getByRole("button", { name: "capitulos", exact: true }).click();
    await page.getByRole("button", { name: /^01\.md/ }).click();
    await page.locator(".viewer h1", { hasText: "Capítulo 1" }).waitFor();
    await shot("leitura");
  } else if (step === "aberto") {
    // O app já estava aberto na memória do projeto: tem que continuar ali, desenhando e respondendo.
    if (!(await page.locator(".panel textarea").first().inputValue()).includes("Lívia vai ao farol")) throw new Error("a tela perdeu o lugar");
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(r)));
    await page.getByRole("tab", { name: "Fichas" }).click();
    await page.getByText("Lívia").first().waitFor();
    await shot("aberto");
  } else if (step === "reinstalado") {
    // Banco novo: o projeto volta da pasta Documentos/Lumna, sem a chave.
    await page.locator(".title strong", { hasText: "O Farol" }).waitFor();
    // A última conversa teve dois trabalhos, e o modelo simulado fecha todos com a mesma frase.
    await page.getByText("O próximo é a chegada ao farol").first().waitFor();
    await page.getByLabel("Memória e arquivos").click();
    await page.locator(".panel textarea").first().waitFor();
    if (!(await page.locator(".panel textarea").first().inputValue()).includes("Lívia vai ao farol")) throw new Error("a memória não voltou");
    await shot("reinstalado");
  } else {
    await page.getByText("O próximo é a chegada ao farol").waitFor();
    await menu();
    await page.getByLabel("Nova conversa").first().click();
    await page.locator(".hello").waitFor();
    if (await page.getByText("Falta a chave").count()) throw new Error("a chave sumiu ao reabrir");
    await send("onde paramos?");
    await page.getByText("Agora a Lívia vai ao farol").waitFor();
    await shot("onde-paramos");
    const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    await page.locator("input[type=file]").setInputFiles({ name: "ponto.png", mimeType: "image/png", buffer: Buffer.from(png, "base64") });
    await page.locator(".pending img").waitFor();
    await send("o que tem aqui?");
    await page.getByText("Vi a imagem").waitFor();
    await page.locator(".sent img").waitFor();
    await shot("anexo");
    // Voz: o microfone de verdade depende do aparelho, então só relata; a gravação usa um som gerado aqui.
    if (!endpoint.startsWith("android:")) await page.context().grantPermissions(["microphone"]).catch(() => {});
    const real = await page.evaluate(() => Promise.race([navigator.mediaDevices.getUserMedia({ audio: true }).then((s) => { s.getTracks().forEach((t) => t.stop()); return "abriu"; }, (e) => e.name), new Promise((r) => setTimeout(() => r("sem resposta"), 8000))]));
    console.log("microfone do sistema:", real);
    await page.evaluate(async (base_url) => {
      const run = (cmd, args) => window.__TAURI_INTERNALS__.invoke("lumna", { cmd, args });
      const p = await run("provider_save", { provider: { id: "", name: "Voz de teste", kind: "openai", base_url }, key: "k" });
      await run("voice_save", { provider_id: p.id, hear: "ouve-1", speak: "fala-1", voice: "ana" });
    }, model);
    await page.reload();
    await page.getByText("Vi a imagem").waitFor();
    await page.evaluate(() => {
      const c = new AudioContext(), o = c.createOscillator(), d = c.createMediaStreamDestination();
      o.connect(d); o.start(); c.resume();
      window.som = [c, o, d];
      // No protótipo: o objeto mediaDevices pode ser recriado e perder a troca.
      MediaDevices.prototype.getUserMedia = async () => d.stream;
    });
    await page.getByLabel("Gravar áudio").click();
    await page.getByText("Gravando 0:01").waitFor();
    await shot("gravando");
    await page.getByLabel("Enviar áudio").click();
    await page.getByText("Ouvi direitinho").waitFor();
    await page.getByText("Falando").waitFor();
    await page.getByLabel("Parar de falar").click();
    await send("faz um app contador");
    const use = async (want) => {
      await page.getByRole("button", { name: "Abrir o app" }).last().click();
      const f = page.frameLocator(".preview iframe");
      await f.locator("#b", { hasText: want }).click();
      if (!(await f.locator("body").evaluate(() => { try { return !parent.document; } catch { return true; } }))) throw new Error("a prévia alcança o app");
      // No Windows e no Android a ponte do Tauri pode existir na moldura; ela não pode obedecer.
      const leak = await f.locator("body").evaluate(async () => {
        const call = window.__TAURI_INTERNALS__?.invoke;
        if (!call) return "";
        return Promise.race([call("lumna", { cmd: "boot", args: {} }).then(() => "respondeu", () => ""), new Promise((r) => setTimeout(() => r(""), 3000))]);
      });
      if (leak) throw new Error("a prévia comanda o app");
      await page.waitForTimeout(500);
    };
    await page.getByRole("button", { name: "Abrir o app" }).waitFor();
    await use("0");
    await shot("previa");
    await page.getByLabel("Fechar prévia").click();
    await use("1");
    await page.locator(".preview-errors", { hasText: "quebrou" }).waitFor();
    await page.getByLabel("Fechar prévia").click();
    // Segura os pontinhos, arrasta até o Code e solta.
    const dots = await page.evaluate(() => {
      const r = [...document.querySelectorAll(".dots")].find((d) => d.offsetWidth).getBoundingClientRect();
      return { x: r.x, y: r.y + r.height / 2, w: r.width, k: devicePixelRatio };
    });
    if (endpoint.startsWith("android:")) {
      // Toque de verdade, pelo sistema: a página não pode rolar nem perder o dedo no caminho.
      const px = (v) => String(Math.round(v * dots.k));
      execFileSync("adb", ["shell", "input", "swipe", px(dots.x + dots.w / 2), px(dots.y), px(dots.x + dots.w * 0.75), px(dots.y), "700"]);
    } else {
      await page.mouse.move(dots.x + dots.w / 2, dots.y);
      await page.mouse.down();
      await page.mouse.move(dots.x + dots.w * 0.75, dots.y, { steps: 8 });
      await page.mouse.up();
    }
    await page.locator('.app[data-area="code"]').waitFor();
    // O Code tem a própria lista; o projeto entra nela pelos três pontinhos em Projetos.
    await page.getByText("Nenhum projeto no Code ainda").waitFor();
    await page.getByLabel("Central", { exact: true }).click();
    await page.getByRole("button", { name: "Projetos", exact: true }).click();
    await page.getByLabel("Opções de O Farol").click();
    await page.getByRole("button", { name: "Passar para o Code" }).click();
    await shot("passar");
    await page.locator(".moved").getByRole("button", { name: "Abrir" }).click();
    await page.locator('.app[data-area="code"] .title strong', { hasText: "O Farol" }).waitFor();
    await send("faz um app contador azul");
    // No celular o cartão fica na aba Conversa: conferir antes de abrir as diferenças.
    await page.getByRole("button", { name: "Rodar projeto" }).last().waitFor();
    await shot("rodar");
    await page.getByRole("button", { name: "Ver o que mudou" }).last().click();
    await page.locator(".code-lines [data-o='+']").first().waitFor();
    await shot("code");
    // De volta a Projetos por dentro, com a conversa aberta. Os passos seguintes contam com ele lá.
    await page.locator("button.title").click();
    await page.getByRole("button", { name: "Passar para Projetos" }).click();
    await page.locator('.app[data-area="projetos"] .title strong', { hasText: "O Farol" }).waitFor();
  }
  console.log(step, "ok");
} catch (e) {
  console.log("falhou depois de:", at, String(e).slice(0, 600));
  at = "diagnóstico da falha";
  const frames = await Promise.race([
    page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r("desenhando")))),
    new Promise((r) => setTimeout(() => r("sem quadros novos"), 3000)),
  ]).catch(String);
  // A ponte com o núcleo ainda responde? Separa tela parada de núcleo parado.
  const ask = (cmd) => page.evaluate((cmd) => Promise.race([
    window.__TAURI_INTERNALS__.invoke("lumna", { cmd, args: {} }).then(() => "respondeu", (e) => "erro " + e),
    new Promise((r) => setTimeout(() => r("sem resposta"), 5000)),
  ]), cmd).catch(String);
  console.log("núcleo:", await ask("boot"), "| pedidos:", await page.evaluate(() => performance.getEntriesByType("resource").slice(-8)
    .map((r) => r.name.split("/").slice(2).join("/") + " " + Math.round(r.startTime) + "+" + Math.round(r.duration)).join(", ")).catch(String));
  console.log("tela:", await page.evaluate(() => document.visibilityState).catch(String), frames);
  await shot("falha-" + step);
  console.log(await page.locator("body").innerText().catch(() => ""));
  throw e;
}
process.exit(0);
