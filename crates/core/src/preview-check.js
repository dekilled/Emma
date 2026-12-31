// Conferência: o app foi aberto escondido. Toca em cada botão e conta o que aconteceu.
(() => {
  const send = (m) => parent.postMessage({ lumna: m }, "*");
  send({ started: true });
  const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  const seen = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !el.disabled; };
  const label = (b) => (b.getAttribute("aria-label") || b.innerText || b.value || b.id || "sem nome").trim().replace(/\s+/g, " ").slice(0, 40);
  const SAMPLE = { number: "1", range: "1", date: "2027-01-15", time: "10:30", "datetime-local": "2027-01-15T10:30", month: "2027-01", week: "2027-W02", email: "teste@exemplo.com", url: "https://exemplo.com", tel: "11999999999", color: "#336699" };
  window.alert = () => {}; window.confirm = () => true; window.prompt = () => "Teste"; window.open = () => null; window.print = () => {};
  async function run() {
    await wait(1200);
    if (!document.body?.innerText.trim() && !document.querySelector("canvas,svg,img,input,button,video")) send({ error: "a tela abre em branco" });
    // Daqui em diante os toques são do teste: nada sai para a internet nem faz som.
    const never = () => new Promise(() => {});
    window.fetch = never;
    XMLHttpRequest.prototype.send = () => {};
    try { navigator.sendBeacon = () => true; } catch { /* só leitura em alguns navegadores */ }
    HTMLMediaElement.prototype.play = () => Promise.resolve();
    const done = new Set();
    for (let turn = 0; turn < 12; turn++) {
      const b = [...document.querySelectorAll("button,input[type=submit],input[type=button],[role=button]")].find((x) => seen(x) && !done.has(label(x)));
      if (!b) break;
      done.add(label(b));
      for (const f of document.querySelectorAll("input,textarea")) {
        if (f.value || !seen(f) || f.readOnly || ["checkbox", "radio", "file", "button", "submit", "reset", "hidden"].includes(f.type)) continue;
        f.value = SAMPLE[f.type] || "Teste";
        f.dispatchEvent(new Event("input", { bubbles: true }));
        f.dispatchEvent(new Event("change", { bubbles: true }));
      }
      b.click();
      await wait(200);
    }
    await wait(200);
    send({ checked: done.size });
  }
  if (document.readyState === "loading") addEventListener("DOMContentLoaded", run); else run();
})();
