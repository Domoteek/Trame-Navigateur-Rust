#!/usr/bin/env node
/**
 * Sonde du cas « champ de carte heberge » du 3-D Secure : un cadre d'un site poste vers une
 * cible nommee (`form target="…"`) de la page du marchand. La cible existe, donc rien ne devrait
 * demander de fenetre.
 *
 * Constat du 2026-12-02 : dans Chrome (mesure Playwright), la banque recoit le POST dans tous
 * les cas ; dans Trame, le cas cross-site demande une fenetre (le moteur n'a pas resolu la
 * cible) et le banc `eprouver-3ds-method.mjs` attendait 0, donc il ne le voyait pas.
 *
 * Trois variantes, pour separer les causes :
 *   parent            : champ heberge sur `localhost`, marchand sur `127.0.0.1` (sites distincts)
 *   parentMemeOrigine : champ heberge sur `127.0.0.1` (meme site que le marchand)
 *   parentCadreSrc    : cross-site, mais la cible nommee du marchand a un `src` (vraie page)
 *
 * La sonde garde le profil (donc `profil/trame.log`) et imprime les lignes de fenetre du journal.
 *
 * Usage : node outils/sonder-parent-3ds.mjs   (TRAME_SANS_AMORCE=1 pour comparer)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19481);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-parent-3ds-"));

const appels = [];
const POSTER = `function poster(doc, cible, action) {
  const form = doc.createElement("form");
  form.method = "post"; form.action = action; form.target = cible;
  const i = doc.createElement("input"); i.type = "hidden"; i.name = "threeDSMethodData"; i.value = "x";
  form.appendChild(i); doc.body.appendChild(form);
  form.submit();
}`;

/** Page du marchand : la cible nommee, puis un cadre heberge qui poste vers elle. */
const marchand = (port, cas, { hebergeHote = "localhost", cibleSrc = false } = {}) => `
  <title>paiement ${cas}</title><body><script>${POSTER}
  const f = document.createElement("iframe"); f.name = "m3ds-${cas}"; f.style.display = "none";
  ${cibleSrc ? `f.src = "http://127.0.0.1:${port}/vide";` : ""}
  document.body.appendChild(f);
  const h = document.createElement("iframe");
  h.src = "http://${hebergeHote}:${port}/heberge?cible=m3ds-${cas}&cas=${cas}";
  document.body.appendChild(h);</script>`;

const PAGES = {
  parent: (port) => marchand(port, "parent", { hebergeHote: "localhost" }),
  parentMemeOrigine: (port) => marchand(port, "parentMemeOrigine", { hebergeHote: "127.0.0.1" }),
  parentCadreSrc: (port) => marchand(port, "parentCadreSrc", { hebergeHote: "localhost", cibleSrc: true }),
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
    html(`<title>champ heberge</title><body><script>${POSTER}
      poster(document, ${JSON.stringify(cible)}, "http://localhost:${port}/methode?cas=${cas}");</script>`);
    return;
  }
  if (u.pathname === "/vide") return html("<title>vide</title>");
  const cas = u.pathname.slice(1);
  if (PAGES[cas]) {
    html(PAGES[cas](port));
    return;
  }
  html("<title>vide</title>");
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const ICI = `http://127.0.0.1:${serveur.address().port}`;

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} ${process.env.TRAME_ARGS_MOTEUR || ""}`.trim(),
  },
  stdio: "ignore",
});
const tuer = () => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};

try {
  const barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(3000);
  console.log("amorce :", process.env.TRAME_SANS_AMORCE ? "NON (comparee)" : "OUI (normale)");
  for (const cas of Object.keys(PAGES)) {
    await barre.evaluer(`(() => {
      const c = document.getElementById("couture");
      c.focus();
      c.value = ${JSON.stringify(`${ICI}/${cas}`)};
      c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: false, bubbles: true, cancelable: true }));
    })()`);
    await pause(4500);
    const recus = appels.filter((a) => a.cas === cas);
    console.log(`${cas.padEnd(18)} appels :`, JSON.stringify(recus));
  }
  const p = (await cibles(PORT_CDP))
    .filter((t) => t.type === "page" && !t.url.includes("surface=") && !t.url.startsWith("devtools"))
    .map((t) => t.url);
  console.log("pages  :", JSON.stringify(p));
  barre.fermer();
} finally {
  tuer();
  serveur.close();
  await pause(800);
  try {
    const journal = readFileSync(join(profil, "trame.log"), "utf8");
    const lignes = journal.split("\n").filter((l) => /fenetre demandee|nouvelle fenetre/i.test(l));
    console.log(`\njournal (${lignes.length} ligne(s) de fenetre) :`);
    for (const l of lignes) console.log("   " + l.slice(0, 220));
  } catch (e) {
    console.log("\njournal illisible :", e.message);
  }
  console.log("\nprofil garde :", profil);
}
