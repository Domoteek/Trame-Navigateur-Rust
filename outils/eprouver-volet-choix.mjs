#!/usr/bin/env node
/**
 * Banc d'essai : pendant « Choisir un élément », la page se range à gauche du volet
 * « Masquer des éléments » (constat de Clément, 2026-12-09 : ce qui était sous le volet ne se
 * choisissait pas). Vrai binaire, Trame caché.
 *
 *   1. volet ouvert : la page passe dessous (largeur entière, comme avant) ;
 *   2. « Choisir » : la page s'arrête au bord du volet, l'élément collé à droite est visible ;
 *   3. Échap : la page reprend toute sa largeur ;
 *   4. nouveau choix, clic réel sur l'élément de droite : règle créée, largeur rendue.
 *
 * Usage : node outils/eprouver-volet-choix.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19499);
const BINAIRE = process.env.TRAME_BINAIRE || path.join(process.cwd(), "target", "release", "trame.exe");
let echecs = 0;
const ok = (c, quoi) => { console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`); if (!c) echecs += 1; };

const HTML = `<!doctype html><title>volet</title><style>body{margin:0;font:16px sans-serif}
#droite{position:fixed;right:8px;top:120px;width:150px;height:90px;background:#c33;color:#fff}</style>
<p>page d'essai</p><div id="droite">collé à droite</div>`;
const serveur = http.createServer((_, r) => { r.writeHead(200, { "content-type": "text/html; charset=utf-8" }); r.end(HTML); });
await new Promise((f) => serveur.listen(0, "127.0.0.1", f));
const PAGE = `http://127.0.0.1:${serveur.address().port}/`;

const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-volet-"));
fs.writeFileSync(path.join(profil, "reglages.json"), JSON.stringify({ astuces: false }));
const enfant = spawn(BINAIRE, [PAGE], {
  env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", TRAME_TAILLE: "1400x850", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
  stdio: "ignore",
});

const largeur = (p) => p.evaluer("window.innerWidth");
const droiteVisible = (p) => p.evaluer(`(()=>{const r=document.getElementById("droite").getBoundingClientRect();return r.right<=window.innerWidth && r.left>=0})()`);
async function attendreLargeur(p, test, delai = 5000) {
  const fin = Date.now() + delai;
  let l = await largeur(p);
  while (!test(l) && Date.now() < fin) { await pause(150); l = await largeur(p); }
  return l;
}

try {
  const page = await connecter((await attendreCible(PORT, PAGE)).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 20000 });
  await pause(1500);
  const barre = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  await barre.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zap" })); true`);
  const panneau = await connecter((await attendreCible(PORT, "zap.html")).webSocketDebuggerUrl);
  await pause(1200);
  const pleine = await largeur(page);
  console.log(`      largeur, volet ouvert : ${pleine}`);

  console.log("\n2. « Choisir un élément »");
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapChoisir" })); true`);
  const etroite = await attendreLargeur(page, (l) => l < pleine - 200);
  console.log(`      largeur pendant le choix : ${etroite}`);
  ok(etroite < pleine - 200, "la page s'arrête au bord du volet");
  ok(await droiteVisible(page), "l'élément collé à droite est visible, donc choisissable");

  // Échap ne s'éprouve pas en Trame caché (le clavier n'y arrive pas) : on appelle la fin du
  // choix qu'Échap appelle (`fin` de zap-choisir.js).
  console.log("\n3. Annuler le choix (ce que fait Échap)");
  await page.evaluer("window.__trame_pick_fin && window.__trame_pick_fin(), true");
  ok((await attendreLargeur(page, (l) => l === pleine)) === pleine, "la page reprend toute sa largeur");

  console.log("\n4. Choisir l'élément de droite au vrai clic");
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapChoisir" })); true`);
  await attendreLargeur(page, (l) => l < pleine - 200);
  await pause(500);
  const c = await page.evaluer(`(()=>{const r=document.getElementById("droite").getBoundingClientRect();return {x:r.left+20,y:r.top+20}})()`);
  await page.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: c.x, y: c.y });
  await pause(150);
  await page.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: c.x + 2, y: c.y + 2 });
  await pause(150);
  await page.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: c.x + 2, y: c.y + 2, button: "left", clickCount: 1 });
  await page.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: c.x + 2, y: c.y + 2, button: "left", clickCount: 1 });
  await pause(600);
  // Le menu du choix : « Masquer … » (première entrée qui masque).
  const entree = await page.evaluer(`(()=>{const b=[...document.querySelectorAll('[data-trame-ui] button')].find(x=>x.textContent.startsWith("Masquer"));if(!b)return null;const q=b.getBoundingClientRect();return {x:q.left+q.width/2,y:q.top+q.height/2,t:b.textContent}})()`);
  ok(!!entree, `menu du choix ouvert sur l'élément de droite (${entree?.t || "rien"})`);
  const cliquer = async (b) => {
    await page.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: b.x, y: b.y });
    await pause(150);
    await page.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: b.x, y: b.y, button: "left", clickCount: 1 });
    await page.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: b.x, y: b.y, button: "left", clickCount: 1 });
    await pause(400);
  };
  if (entree) {
    await cliquer(entree);
    // Deuxième étape du menu : que faire de l'élément.
    const masquer = await page.evaluer(`(()=>{const b=[...document.querySelectorAll('[data-trame-ui] button')].find(x=>x.textContent.trim()==="Masquer");if(!b)return null;const q=b.getBoundingClientRect();return {x:q.left+q.width/2,y:q.top+q.height/2}})()`);
    if (masquer) await cliquer(masquer);
  }
  await pause(2000);
  const fichierZap = path.join(profil, "zap.json");
  const regles = fs.existsSync(fichierZap) ? JSON.parse(fs.readFileSync(fichierZap, "utf8") || "[]") : [];
  console.log(`      règles : ${JSON.stringify(regles.map((r) => ({ s: r.selecteur, t: r.titre, l: r.libelle })))}`);
  console.log(`      encore en choix : ${await page.evaluer("document.documentElement.hasAttribute('data-trame-choix')")}`);
  ok(regles.some((r) => /droite/.test(`${r.selecteur} ${r.titre} ${r.libelle}`)), "règle créée pour l'élément de droite");
  ok((await attendreLargeur(page, (l) => l === pleine)) === pleine, "choix fait : la page reprend toute sa largeur");
  ok(await page.evaluer(`getComputedStyle(document.getElementById("droite")).display === "none"`), "l'élément est masqué");

  // 5. Demande de Clément (2026-12-09) : un clic ailleurs range le volet — mais pas les clics du
  // choix lui-même (étape 4, le volet doit être resté ouvert).
  console.log("\n5. Un clic dans la page range le volet");
  const voletVisible = () => panneau.evaluer("document.visibilityState === 'visible'");
  ok(await voletVisible(), "après le choix (fait en cliquant dans la page), le volet est resté ouvert");
  await page.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: 60, y: 300 });
  await page.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: 60, y: 300, button: "left", clickCount: 1 });
  await page.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: 60, y: 300, button: "left", clickCount: 1 });
  let range = false;
  for (let i = 0; i < 20 && !range; i++) { await pause(150); range = !(await voletVisible()); }
  ok(range, "un clic dans la page range le volet");
} catch (e) {
  console.log(`  ECHEC ${e.message}`);
  echecs += 1;
} finally {
  try { execFileSync("taskkill", ["/F", "/T", "/PID", String(enfant.pid)], { stdio: "ignore" }); } catch { /* parti */ }
  serveur.close();
  await pause(1500);
  try { fs.rmSync(profil, { recursive: true, force: true }); } catch { /* moteur */ }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout passe");
process.exit(echecs ? 1 : 0);
