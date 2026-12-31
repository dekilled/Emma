// Chat de voz ao vivo num plug-in: ele fala, a Emma responde em voz alta e o microfone abre de novo sozinho.
import { readFileSync } from "node:fs";

export async function aoVivo(page, model) {
  const html = readFileSync(new URL("./chat-ao-vivo.html", import.meta.url), "utf8");
  await page.evaluate(async ({ html, model }) => {
    const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke("lumna", { cmd, args });
    const v = await call("provider_save", { provider: { id: "", name: "Voz de teste", kind: "openai", base_url: model }, key: "k" });
    await call("voice_save", { provider_id: v.id, hear_id: v.id, hear: "ouve-1", speak: "fala-1", voice: "ana" });
    await call("plugin_create", { manifest: { id: "chat-ao-vivo", name: "Chat ao vivo", icon: "🎙️", permissions: ["voice", "emma"] }, html });
    // Voz de mentira: fala um segundo e meio, cala dois, e assim por diante.
    const c = new AudioContext(), o = c.createOscillator(), g = c.createGain(), d = c.createMediaStreamDestination();
    g.gain.value = 0;
    o.connect(g).connect(d);
    o.start();
    for (let i = 0; i < 60; i++) {
      g.gain.setValueAtTime(0.8, c.currentTime + 1 + i * 3.5);
      g.gain.setValueAtTime(0, c.currentTime + 2.5 + i * 3.5);
    }
    window.trilhas = [];
    window.microfone = MediaDevices.prototype.getUserMedia;
    MediaDevices.prototype.getUserMedia = async () => { await c.resume(); const s = d.stream.clone(); window.trilhas.push(...s.getTracks()); return s; };
  }, { html, model });
  await page.getByLabel("Central", { exact: true }).first().click();
  await page.locator(".central-open", { hasText: "Chat ao vivo" }).click();
  const tela = page.frameLocator(".plugin-frame");
  await tela.locator("#go").click();
  await page.locator(".mic-on").waitFor();
  await tela.locator(".ela", { hasText: "Tô te ouvindo ao vivo. Pode continuar!" }).nth(1).waitFor();
  if (await page.locator(".plugin-stage .preview-errors").count()) throw new Error(await page.locator(".plugin-stage .preview-errors").innerText());
  await page.getByLabel("Central", { exact: true }).first().click();
  await page.locator(".cards").first().waitFor();
  await page.waitForTimeout(400);
  const abertas = await page.evaluate(async () => {
    const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke("lumna", { cmd, args });
    MediaDevices.prototype.getUserMedia = window.microfone;
    await call("plugin_delete", { id: "chat-ao-vivo" });
    for (const p of (await call("boot", {})).projects) if (p.name === "Chat ao vivo") await call("project_delete", { id: p.id });
    await call("voice_save", {});
    return window.trilhas.filter((t) => t.readyState === "live").length;
  });
  if (abertas) throw new Error("o microfone ficou aberto depois de sair da tela");
  console.log("chat de voz ao vivo: ok");
}
