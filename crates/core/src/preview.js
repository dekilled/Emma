(() => {
  const send = (m) => parent.postMessage({ lumna: m }, "*");
  const make = (data, changed) => {
    const api = {
      getItem: (k) => (Object.hasOwn(data, k) ? data[k] : null),
      setItem: (k, v) => { data[k] = String(v); changed(); },
      removeItem: (k) => { delete data[k]; changed(); },
      clear: () => { for (const k in data) delete data[k]; changed(); },
      key: (i) => Object.keys(data)[i] ?? null,
    };
    return new Proxy(api, {
      get: (t, k) => (k === "length" ? Object.keys(data).length : k in t ? t[k] : data[k]),
      set: (t, k, v) => { t.setItem(k, v); return true; },
      deleteProperty: (t, k) => { t.removeItem(k); return true; },
      has: (t, k) => k in t || k in data,
      ownKeys: () => Object.keys(data),
      getOwnPropertyDescriptor: (t, k) => (k in data ? { value: data[k], enumerable: true, configurable: true, writable: true } : undefined),
    });
  };
  const saved = __DADOS__;
  let timer;
  const flush = () => { clearTimeout(timer); timer = 0; send({ save: { ...saved } }); };
  Object.defineProperty(window, "localStorage", { value: make(saved, () => { timer ||= setTimeout(flush, 150); }) });
  Object.defineProperty(window, "sessionStorage", { value: make({}, () => {}) });
  addEventListener("pagehide", () => timer && flush());

  const fail = (t) => send({ error: String(t).slice(0, 1000) });
  addEventListener("error", (e) => {
    const el = e.target;
    if (el && el !== window) fail(`Não carregou: ${el.src || el.href || el.tagName}`);
    // O WebKit do Linux esconde o detalhe do que quebra dentro de um clique.
    else if (/^Script error/.test(e.message)) fail("Um script do app quebrou, e o sistema não informou onde.");
    else fail(`${e.message} (${(e.filename || "").split("/").pop()}:${e.lineno})`);
  }, true);
  addEventListener("unhandledrejection", (e) => fail(e.reason?.stack || e.reason));
  const log = console.error;
  console.error = (...a) => { log(...a); fail(a.map((x) => x?.stack || (typeof x === "object" ? JSON.stringify(x) : x)).join(" ")); };
})();
