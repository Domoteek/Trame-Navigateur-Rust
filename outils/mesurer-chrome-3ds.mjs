#!/usr/bin/env node
/**
 * Mesure de reference dans le VRAI Chrome installe (`chrome.exe`), pour comparer avec Trame.
 *
 * Pourquoi ce fichier existe : le banc `eprouver-3ds-method.mjs` compare Trame a « ce que fait
 * Chrome », et cette comparaison etait faite avec le Chromium de Playwright, qui n'est pas
 * Chrome (il est lance avec des arguments d'automatisation). Ici, Chrome est lance tel quel
 * (`--headless=new`, profil neuf) et pilote en CDP, sans dependance.
 *
 * Le cas mesure : un cadre heberge sur un AUTRE site poste (`form method=post target=…`) vers
 * une cible nommee de la page du marchand.
 *   parent            : champ heberge sur `localhost`, marchand sur `127.0.0.1` (sites distincts)
 *   parentMemeOrigine : champ heberge sur `127.0.0.1` (meme site)
 *
 * Usage : node outils/mesurer-chrome-3ds.mjs [chemin-de-chrome]
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const CHROME = process.argv[2] || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const PORT_CDP = Number(process.env.CHROME_PORT_ESSAI || 19490);
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

const appels = [];
const POSTER = `function poster(doc, cible, action) {
  const form = doc.createElement("form");
  form.method = "post"; form.action = action; form.target = cible;
  const i = doc.createElement("input"); i.type = "hidden"; i.name = "threeDSMethodData"; i.value = "x";
  form.appendChild(i); doc.body.appendChild(form);
  form.submit();
}`;

const PAGES = {
  parent: (port) => `
    <title>parent</title><body><script>${POSTER}
    const f = document.createElement("iframe"); f.name = "m3ds"; f.style.display = "none";
    document.body.appendChild(f);
    const h = document.createElement("iframe");
    h.src = "http://localhost:${port}/heberge?cible=m3ds&cas=parent";
    document.body.appendChild(h);</script>`,
  parentMemeOrigine: (port) => `
    <title>parentMemeOrigine</title><body><script>${POSTER}
    const f = document.createElement("iframe"); f.name = "m3ds"; f.style.display = "none";
    document.body.appendChild(f);
    const h = document.createElement("iframe");
    h.src = "http://127.0.0.1:${port}/heberge?cible=m3ds&cas=parentMemeOrigine";
    document.body.appendChild(h);</script>`,
  // Fenetre nommee qui n'existe pas : Chrome ouvre une fenetre AVEC le POST si un geste l'a
  // demandee, et la bloque sinon. C'est le cas « challenge 3-D Secure ».
  fenetreGeste: (port) => `
    <title>fenetreGeste</title><body><button id="payer" style="width:200px;height:60px">Payer</button>
    <script>${POSTER}
    document.getElementById("payer").addEventListener("click", () => {
      window.__geste = !!(navigator.userActivation && navigator.userActivation.isActive);
      poster(document, "fenetre-3ds", "http://localhost:${port}/methode?cas=fenetreGeste");
    });</script>`,
  fenetre: (port) => `
    <title>fenetre</title><body><script>${POSTER}
    poster(document, "fenetre-3ds", "http://localhost:${port}/methode?cas=fenetre");</script>`,
};

const serveur = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  const port = serveur.address().port;
  const html = (c) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(c);
  };
  if (u.pathname === "/methode") {
    let b = "";
    req.on("data", (d) => (b += d));
    req.on("end", () => {
      appels.push({ cas: u.searchParams.get("cas"), methode: req.method, donnees: b.includes("threeDSMethodData") });
      html("<title>methode</title><p>ok</p>");
    });
    return;
  }
  if (u.pathname === "/heberge") {
    const cible = u.searchParams.get("cible");
    const cas = u.searchParams.get("cas");
    html(`<title>heberge</title><body><script>${POSTER}
      poster(document, ${JSON.stringify(cible)}, "http://localhost:${port}/methode?cas=${cas}");</script>`);
    return;
  }
  const cas = u.pathname.slice(1);
  if (PAGES[cas]) {
    html(PAGES[cas](port));
    return;
  }
  html("<title>vide</title>");
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const ICI = `http://127.0.0.1:${serveur.address().port}`;

const profil = mkdtempSync(join(tmpdir(), "chrome-3ds-"));
// `--headless=new` ne bloque AUCUNE fenetre surgissante (mesure du 2026-12-02 : il laisse
// passer un POST sans geste, alors que le banc affirme le contraire). Pour eprouver le
// bloqueeur, il faut un Chrome VISIBLE : CHROME_VISIBLE=1.
const args = process.env.CHROME_VISIBLE
  ? ["--window-position=40,40", "--window-size=900,700"]
  : ["--headless=new"];
const chrome = spawn(CHROME, [
  ...args,
  `--remote-debugging-port=${PORT_CDP}`,
  `--user-data-dir=${profil}`,
  "--no-first-run",
  "--no-default-browser-check",
  "about:blank",
], { stdio: "ignore" });

const cibles = async () => {
  try {
    return await (await fetch(`http://127.0.0.1:${PORT_CDP}/json/list`)).json();
  } catch {
    return [];
  }
};

let ws;
try {
  let cible;
  for (let i = 0; i < 60 && !cible; i += 1) {
    await pause(300);
    cible = (await cibles()).find((t) => t.type === "page");
  }
  if (!cible) throw new Error("Chrome n'a pas expose de cible CDP");
  ws = new WebSocket(cible.webSocketDebuggerUrl);
  await new Promise((r, j) => {
    ws.addEventListener("open", r);
    ws.addEventListener("error", () => j(new Error("WebSocket refuse")));
  });
  let id = 0;
  const envoyer = (method, params = {}) => {
    id += 1;
    const mien = id;
    return new Promise((resoudre, rejeter) => {
      const ecoute = (e) => {
        const m = JSON.parse(e.data);
        if (m.id !== mien) return;
        ws.removeEventListener("message", ecoute);
        if (m.error) rejeter(new Error(JSON.stringify(m.error)));
        else resoudre(m.result);
      };
      ws.addEventListener("message", ecoute);
      ws.send(JSON.stringify({ id: mien, method, params }));
    });
  };
  await envoyer("Page.enable");
  console.log("Chrome :", (await envoyer("Browser.getVersion")).product);
  for (const cas of Object.keys(PAGES)) {
    await envoyer("Page.navigate", { url: `${ICI}/${cas}` });
    await pause(4000);
    if (cas === "fenetreGeste") {
      // Un vrai clic : evenement souris CDP, comme un doigt sur l'ecran.
      const r = await envoyer("Runtime.evaluate", {
        expression: `(() => { const b = document.getElementById("payer").getBoundingClientRect();
          return { x: Math.round(b.x + b.width / 2), y: Math.round(b.y + b.height / 2) }; })()`,
        returnByValue: true,
      });
      for (const type of ["mousePressed", "mouseReleased"]) {
        await envoyer("Input.dispatchMouseEvent", { type, x: r.result.value.x, y: r.result.value.y, button: "left", clickCount: 1 });
      }
      await pause(4000);
    }
    const recus = appels.filter((a) => a.cas === cas);
    console.log(`${cas.padEnd(18)} appels :`, JSON.stringify(recus));
  }
} finally {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(chrome.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
  serveur.close();
  await pause(500);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* profil verrouille */
  }
}
