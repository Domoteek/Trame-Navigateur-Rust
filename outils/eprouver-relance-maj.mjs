#!/usr/bin/env node
/**
 * Banc de la RELANCE APRÈS MISE À JOUR (2026-12-04) : juste après l'installation automatique de la
 * 0.4.110, Gmail restait à moitié chargé chez Clément (icônes, logo, image du thème absents ;
 * journal : « premier chargement sans fin après 30 s »), sur ses deux PC. Fermer puis rouvrir
 * Trame réparait.
 *
 * Le banc imite la mise à jour sur un profil jetable, Trame caché :
 *   1. une instance A charge une page pleine d'images (mises en cache) ;
 *   2. A est fermée d'un coup (`taskkill /F` sur trame.exe seul : les processus du moteur
 *      restent orphelins, comme quand l'installeur ferme Trame) ;
 *   3. une instance B est relancée AUSSITÔT sur le même profil, par `cmd /C start` (comme le
 *      script de mise à jour) ;
 *   4. dans B, l'onglet restauré doit finir de charger et ses images doivent s'afficher.
 * Témoin : même chose avec 12 s d'attente avant la relance (`--temoin`).
 *
 * Usage : node outils/eprouver-relance-maj.mjs [--temoin]   (TRAME_BINAIRE=… pour un autre binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const TEMOIN = process.argv.includes("--temoin");
const PORT_A = 19483;
const PORT_B = 19484;
const profil = mkdtempSync(join(tmpdir(), "trame-relance-maj-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

// Un PNG 1×1 valide.
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64"
);
const IMAGES = 80;
const serveur = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  if (u.pathname.startsWith("/img/")) {
    res.writeHead(200, { "content-type": "image/png", "cache-control": "public, max-age=86400" });
    res.end(PNG);
    return;
  }
  if (u.pathname === "/fond.png") {
    res.writeHead(200, { "content-type": "image/png", "cache-control": "public, max-age=86400" });
    res.end(PNG);
    return;
  }
  // Service worker, comme Gmail : il intercepte toutes les requêtes de la page, images comprises.
  if (u.pathname === "/sw.js") {
    res.writeHead(200, { "content-type": "text/javascript", "cache-control": "no-cache" });
    res.end(`self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("fetch", (e) => e.respondWith(caches.open("banc").then(async (c) => {
  const vu = await c.match(e.request);
  if (vu) return vu;
  const r = await fetch(e.request);
  if (r.ok && e.request.method === "GET") c.put(e.request, r.clone());
  return r;
})));`);
    return;
  }
  res.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-cache" });
  const imgs = Array.from({ length: IMAGES }, (_, i) => `<img width="16" height="16" src="/img/${i}.png">`).join("");
  res.end(`<!doctype html><title>banc relance</title><body style="background:url(/fond.png)">${imgs}
<script>navigator.serviceWorker && navigator.serviceWorker.register("/sw.js");</script></body>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const PAGE = `http://127.0.0.1:${serveur.address().port}/banc-relance`;

const env = (port) => ({
  ...process.env,
  TRAME_PROFIL: profil,
  TRAME_CACHEE: "1",
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
});
const tuerTrame = (pid) => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};
const tuerToutTrameDuProfil = () => {
  // Ménage final : tout trame.exe lancé depuis le binaire du banc.
  try {
    const sortie = execFileSync("powershell", [
      "-NoProfile",
      "-Command",
      `Get-CimInstance Win32_Process -Filter "Name='trame.exe'" | Where-Object { $_.ExecutablePath -eq '${BINAIRE.replace(/\//g, "\\")}' } | ForEach-Object { $_.ProcessId }`,
    ]).toString();
    for (const pid of sortie.split(/\s+/).filter(Boolean)) tuerTrame(pid);
  } catch {
    /* rien */
  }
};

async function etatPage(port) {
  let cible;
  for (let i = 0; i < 90 && !cible; i++) {
    cible = (await cibles(port)).find((t) => t.type === "page" && t.url.includes("/banc-relance"));
    if (!cible) await pause(500);
  }
  if (!cible) return null;
  const page = await connecter(cible.webSocketDebuggerUrl);
  await page.envoyer("Runtime.enable");
  const debut = Date.now();
  let etat;
  while (Date.now() - debut < 20000) {
    etat = await page.evaluer(`({ pret: document.readyState, images: document.images.length,
      affichees: [...document.images].filter(i => i.complete && i.naturalWidth > 0).length })`);
    if (etat.pret === "complete" && etat.affichees === etat.images && etat.images > 0) break;
    await pause(500);
  }
  etat.ms = Date.now() - debut;
  page.fermer();
  return etat;
}

try {
  // 1. Instance A : la page entre dans le cache et dans la session.
  const a = spawn(BINAIRE, [], { env: env(PORT_A), stdio: "ignore" });
  const barre = await connecter((await attendreCible(PORT_A, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(2500);
  await barre.evaluer(`(() => { const c = document.getElementById("couture"); c.focus(); c.value = ${JSON.stringify(PAGE)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })); })()`);
  const etatA = await etatPage(PORT_A);
  console.log("\ninstance A :", JSON.stringify(etatA));
  ok(etatA && etatA.pret === "complete" && etatA.affichees === IMAGES, "A charge la page et ses images");
  await pause(3000);
  // Une deuxième visite : la page est alors CONTRÔLÉE par le service worker (comme Gmail).
  const cA = (await cibles(PORT_A)).find((t) => t.type === "page" && t.url.includes("/banc-relance"));
  const pA = await connecter(cA.webSocketDebuggerUrl);
  await pA.envoyer("Runtime.enable");
  await pA.envoyer("Page.enable");
  await pA.envoyer("Page.reload", {});
  await pause(3000);
  const controlee = await pA.evaluer("!!(navigator.serviceWorker && navigator.serviceWorker.controller)");
  pA.fermer();
  ok(controlee, "dans A, la page est contrôlée par son service worker");
  await pause(2000);

  // 2. Fermeture brutale de trame.exe seul, comme l'installeur.
  barre.fermer();
  tuerTrame(a.pid);
  if (TEMOIN) await pause(12000);

  // 3. Relance aussitôt, par cmd /C start, comme le script de mise à jour.
  spawn("cmd", ["/C", "start", '""', BINAIRE], { env: env(PORT_B), stdio: "ignore", windowsHide: true, shell: false });
  const barreB = await connecter((await attendreCible(PORT_B, "surface=barre")).webSocketDebuggerUrl);
  await barreB.envoyer("Runtime.enable");
  await pause(3000);
  // La session de A n'a pas toujours eu le temps d'être écrite : on rouvre la page dans B.
  if (!(await cibles(PORT_B)).some((t) => t.url.includes("/banc-relance"))) {
    await barreB.evaluer(`(() => { const c = document.getElementById("couture"); c.focus(); c.value = ${JSON.stringify(PAGE)};
      c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })); })()`);
  }
  const etatB = await etatPage(PORT_B);
  console.log(`\ninstance B (${TEMOIN ? "relance après 12 s" : "relance immédiate"}) :`, JSON.stringify(etatB));
  if (!etatB) {
    console.log("   cibles :", JSON.stringify((await cibles(PORT_B)).map((t) => t.type + " " + t.url.slice(0, 80))));
    try {
      const journal = readFileSync(join(profil, "trame.log"), "utf8").split(/\r?\n/);
      const i = journal.map((l) => l.includes("Trame demarre")).lastIndexOf(true);
      console.log("   journal de B :\n     " + journal.slice(i).filter((l) => !/taille de fenetre/.test(l)).slice(0, 40).join("\n     "));
    } catch (e) {
      console.log("   journal illisible :", e.message);
    }
  }
  ok(!!etatB, "B rouvre l'onglet de la session");
  ok(etatB && etatB.pret === "complete", "B finit de charger la page");
  ok(etatB && etatB.affichees === IMAGES, `B affiche les ${IMAGES} images`);
} finally {
  tuerToutTrameDuProfil();
  serveur.close();
  await pause(1500);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* profil encore verrouille */
  }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout est bon");
process.exit(echecs ? 1 : 0);
