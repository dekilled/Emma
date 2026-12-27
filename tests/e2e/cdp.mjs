// Mesmo roteiro do Linux para Windows (WebView2) e Android (WebView), pela porta de depuração.
// Uso: node cdp.mjs criar|reabrir http://127.0.0.1:9222 http://endereco-do-modelo-simulado
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";

const [step, endpoint, model] = process.argv.slice(2);
const shots = process.env.SHOTS ?? "telas";
mkdirSync(shots, { recursive: true });

let browser;
for (let i = 0; !browser; i++) {
  browser = await chromium.connectOverCDP(endpoint).catch((e) => {
    if (i > 60) throw e;
    return new Promise((r) => setTimeout(r, 1000));
  });
}
let page;
for (let i = 0; !page && i < 60; i++) {
  page = browser.contexts().flatMap((c) => c.pages()).find((p) => /tauri\.localhost/.test(p.url()));
  if (!page) await new Promise((r) => setTimeout(r, 1000));
}
if (!page) throw new Error("tela do Lumna não encontrada");
page.setDefaultTimeout(60000);
const shot = (n) => page.screenshot({ path: `${shots}/${n}.png` }).catch(() => {});
const send = async (t) => {
  await page.getByLabel("Mensagem", { exact: true }).fill(t);
  await page.getByLabel("Enviar").click();
};
const menu = async () => {
  const b = page.getByLabel("Abrir menu");
  if (await b.isVisible()) await b.click();
};

try {
  if (step === "criar") {
    await page.getByRole("button", { name: "Cadastrar chave" }).click();
    await page.getByLabel("Endereço da API").first().fill(model);
    await page.getByLabel("Chave de API").first().fill("sk-gui-teste");
    await page.getByRole("button", { name: "Salvar provedor" }).first().click();
    await page.getByText("Salvo", { exact: true }).waitFor();
    console.log("cofre:", await page.locator(".sheet section p").first().innerText());
    if (await page.locator(".sheet .note.warn").count()) throw new Error("sem cofre do sistema");
    await shot("config");
    await page.getByLabel("Fechar", { exact: true }).click();
    await menu();
    await page.getByLabel("Novo projeto").first().click();
    await page.getByLabel("Nome", { exact: true }).fill("O Farol");
    await page.getByRole("button", { name: "Criar projeto" }).click();
    await page.locator(".title strong", { hasText: "O Farol" }).waitFor();
    await send("manda ver no cap 1");
    await page.getByText("O próximo é a chegada ao farol").waitFor();
    await page.getByText("conferido no disco").waitFor();
    await page.locator(".working").waitFor({ state: "detached" });
    await shot("chat");
  } else {
    await page.getByText("O próximo é a chegada ao farol").waitFor();
    await menu();
    await page.getByLabel("Nova conversa").first().click();
    await page.locator(".hello").waitFor();
    if (await page.getByText("Falta a chave").count()) throw new Error("a chave sumiu ao reabrir");
    await send("onde paramos?");
    await page.getByText("Agora a Lívia vai ao farol").waitFor();
    await shot("onde-paramos");
  }
  console.log(step, "ok");
} catch (e) {
  await shot("falha-" + step);
  console.log(await page.locator("body").innerText().catch(() => ""));
  throw e;
}
process.exit(0);
