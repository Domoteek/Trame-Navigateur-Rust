#!/usr/bin/env node
/**
 * Banc d'essai du « 3-D Secure Method », sur le vrai binaire (paiement Cofidis en 4 fois raté
 * chez Clément le 2026-12-02 : l'onglet du paiement a fini sur la page d'erreur JSON du serveur
 * de la banque, `.../methodUrl/threedsmethod/30006`, au lieu de continuer).
 *
 * Le 3DS Method : la page de paiement poste en CACHÉ (formulaire `method="post"` vers un `<iframe>`
 * invisible, ou vers une fenêtre nommée) des données à la banque, puis continue seule. Si Trame
 * transforme ce POST en simple navigation de l'onglet (GET, sans les données), le serveur de la
 * banque répond une erreur et la page de paiement est perdue.
 *
 * Deux « sites » sans sortir de la machine : le marchand sur 127.0.0.1, le champ de carte hébergé
 * (cadre d'un autre site) sur localhost, la « banque » sur les deux. Le serveur note chaque appel
 * à /methode avec sa méthode HTTP.
 *
 * Usage : node outils/eprouver-3ds-method.mjs   (TRAME_BINAIRE=… pour un autre binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19479);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-3ds-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

/** Appels reçus par la « banque » : { cas, methode }. */
const appels = [];

// Les cas : qui poste, et vers quelle cible.
// Cas à geste : la page de paiement pose un bouton, c'est le BANC qui clique (vrai clic CDP,
// donc une vraie activation utilisateur). `window.__geste` dit si la page a bien vu le geste,
// ce qui sépare « le geste n'est pas arrivé » de « le moteur refuse la fenêtre ».
const PAGE_GESTE = (port) => `<!doctype html><title>paiement fenetreGeste</title><body>
  <button id="payer">Payer</button>
  <script>${POSTER}
  document.getElementById("payer").addEventListener("click", () => {
    window.__geste = !!(navigator.userActivation && navigator.userActivation.isActive);
    poster(document, "fenetre-3ds-geste", "http://localhost:${port}/methode?cas=fenetreGeste");
  });</script>`;

const CAS = {
  // Le marchand poste vers un cadre caché de SA page.
  cadre: (port) => `
    const f = document.createElement("iframe"); f.name = "m3ds"; f.style.display = "none";
    document.body.appendChild(f);
    poster(document, "m3ds", "http://localhost:${port}/methode?cas=cadre");`,
  // Le champ de carte hébergé (autre site) poste vers un cadre caché de la page du MARCHAND.
  parent: (port) => `
    const f = document.createElement("iframe"); f.name = "m3ds-parent"; f.style.display = "none";
    document.body.appendChild(f);
    const h = document.createElement("iframe");
    h.src = "http://localhost:${port}/heberge?cible=m3ds-parent&cas=parent";
    document.body.appendChild(h);`,
  // Cible qui n'existe pas : le moteur demande une fenêtre. Chrome ouvrirait un onglet AVEC le POST.
  fenetre: (port) => `poster(document, "fenetre-3ds", "http://localhost:${port}/methode?cas=fenetre");`,
  // Même chose depuis le cadre hébergé.
  fenetreHeberge: (port) => `
    const h = document.createElement("iframe");
    h.src = "http://localhost:${port}/heberge?cible=introuvable-3ds&cas=fenetreHeberge";
    document.body.appendChild(h);`,
};

const POSTER = `function poster(doc, cible, action) {
  const form = doc.createElement("form");
  form.method = "post"; form.action = action; form.target = cible;
  const i = doc.createElement("input"); i.type = "hidden"; i.name = "threeDSMethodData"; i.value = "eyJ0aHJlZURTU2VydmVyVHJhbnNJRCI6IjEifQ";
  form.appendChild(i); doc.body.appendChild(form);
  form.submit();
}`;

const serveur = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  const port = serveur.address().port;
  const html = (corps) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(corps);
  };
  if (u.pathname === "/methode") {
    let corps = "";
    req.on("data", (d) => (corps += d));
    req.on("end", () => {
      appels.push({ cas: u.searchParams.get("cas"), methode: req.method, donnees: corps.includes("threeDSMethodData") });
      if (req.method !== "POST") {
        res.writeHead(500, { "content-type": "application/json" });
        res.end(`{"httpStatus":"INTERNAL_SERVER_ERROR"}`);
        return;
      }
      html(`<!doctype html><title>methode ok</title><p>ok</p>`);
    });
    return;
  }
  if (u.pathname === "/heberge") {
    const cible = u.searchParams.get("cible");
    const cas = u.searchParams.get("cas");
    html(`<!doctype html><title>champ heberge</title><body><script>${POSTER}
      poster(document, ${JSON.stringify(cible)}, "http://localhost:${port}/methode?cas=${cas}");</script>`);
    return;
  }
  if (u.pathname === "/fenetreGeste") {
    html(PAGE_GESTE(port));
    return;
  }
  const cas = u.pathname.slice(1);
  if (CAS[cas]) {
    html(`<!doctype html><title>paiement ${cas}</title><body><p>paiement ${cas}</p><script>${POSTER}
      ${CAS[cas](port)}</script>`);
    return;
  }
  html(`<!doctype html><title>vide</title>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const ICI = `http://127.0.0.1:${serveur.address().port}`;

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP}`,
  },
  stdio: "ignore",
});
// Un Trame caché ignore `taskkill` sans /F : il resterait vivant avec son port de débogage.
const tuer = () => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};

const pages = async () =>
  (await cibles(PORT_CDP))
    .filter((t) => t.type === "page" && !t.url.includes("surface=") && !t.url.startsWith("devtools"))
    .map((t) => t.url);

let barre;
async function aller(url) {
  await barre.evaluer(`(() => {
    const c = document.getElementById("couture");
    c.focus();
    c.value = ${JSON.stringify(url)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: false, bubbles: true, cancelable: true }));
  })()`);
}

try {
  barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(3000);

  for (const cas of Object.keys(CAS)) {
    await aller(`${ICI}/${cas}`);
    await pause(4000);
    const p = await pages();
    const recus = appels.filter((a) => a.cas === cas);
    console.log(`\n${cas}`);
    console.log("   appels :", JSON.stringify(recus), " pages :", JSON.stringify(p));
    ok(recus.every((a) => a.methode === "POST" && a.donnees), "la banque ne reçoit jamais un GET vide");
    // Mesure du 2026-12-02 (Chrome 158, fenêtre visible ET `--headless=new` ; banc
    // `mesurer-chrome-3ds.mjs`) : Chrome envoie le POST que la fenêtre soit demandée après un
    // geste ou non — son bloqueur de fenêtres ne vise pas les formulaires. Trame accorde donc
    // toujours. Le cas `parent` (cadre d'un autre site visant un cadre du marchand) va PLUS LOIN
    // que Chrome : Chromium n'y résout pas la cible et Chrome n'envoie rien (mesuré), alors que
    // la fenêtre accordée par Trame porte le POST.
    ok(recus.length === 1, cas === "parent" ? "cross-site : le POST est sauvé (Chrome, lui, n'envoie rien)" : "la banque reçoit le POST");
    ok(p.some((u) => u.endsWith(`/${cas}`)), "la page de paiement reste dans son onglet");
    // 2026-12-04 : la fenêtre accordée par la 0.4.107 montrait la réponse brute de la banque
    // (« null ») et restait ouverte. Une cible nommée introuvable part dans un cadre invisible.
    ok(!p.some((u) => u.includes("/methode")), "aucune fenêtre à part (réponse de la banque invisible)");
  }

  // Cas à geste : un VRAI clic (évènement souris CDP) sur le bouton de la page de paiement.
  // C'est le cas du paiement réel de Clément ; il n'était pas couvert.
  await aller(`${ICI}/fenetreGeste`);
  await pause(4000);
  const cibleGeste = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.endsWith("/fenetreGeste"));
  if (!cibleGeste) throw new Error("page fenetreGeste introuvable");
  const page = await connecter(cibleGeste.webSocketDebuggerUrl);
  await page.envoyer("Runtime.enable");
  const coin = await page.evaluer(`(() => {
    const r = document.getElementById("payer").getBoundingClientRect();
    return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };
  })()`);
  for (const type of ["mousePressed", "mouseReleased"]) {
    await page.envoyer("Input.dispatchMouseEvent", { type, x: coin.x, y: coin.y, button: "left", clickCount: 1 });
  }
  await pause(4000);
  const gesteVu = await page.evaluer("window.__geste === true");
  page.fermer();
  const pGeste = await pages();
  const recusGeste = appels.filter((a) => a.cas === "fenetreGeste");
  console.log("\nfenetreGeste");
  console.log("   appels :", JSON.stringify(recusGeste), " pages :", JSON.stringify(pGeste));
  ok(gesteVu, "la page voit le geste (activation utilisateur)");
  ok(recusGeste.length === 1 && recusGeste[0].methode === "POST" && recusGeste[0].donnees, "fenêtre accordée après un geste : la banque reçoit le POST");
  ok(pGeste.some((u) => u.endsWith("/fenetreGeste")), "la page de paiement reste dans son onglet");
  ok(!pGeste.some((u) => u.includes("/methode")), "aucune fenêtre à part après le geste non plus");
} finally {
  tuer();
  serveur.close();
  await pause(800);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* profil encore verrouille : il restera dans Temp */
  }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout est bon");
process.exit(echecs ? 1 : 0);
