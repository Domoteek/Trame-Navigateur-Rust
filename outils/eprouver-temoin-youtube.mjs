#!/usr/bin/env node
/**
 * Banc d'essai du témoin publicitaire de YouTube servi par Trame, sur le vrai binaire, en fenêtre
 * cachée (ne vole pas le focus).
 *
 * Fenêtre « De quelles extensions disposez-vous ? » chez un fils (2026-11-29) : le lecteur de
 * YouTube charge `static.doubleclick.net/instream/ad_status.js` et transmet s'il a pu le lire ;
 * AdGuard (DNS de la maison) répond 0.0.0.0 pour ce domaine, donc YouTube croit à un bloqueur.
 * Trame sert désormais ce fichier lui-même (`moteur_ext::reponse_locale`).
 *
 * L'anti-pistage « stricte » le refuse aussi, avant toute interception (ERR_BLOCKED_BY_CLIENT,
 * même depuis youtube.com) : depuis la 0.4.104, l'équilibrée est le défaut et un profil en
 * « stricte » y passe une fois (`Reglages::migrer_pistage`).
 *
 * Part d'un profil d'avant la 0.4.104 en « stricte ». Vérifie : le passage unique en équilibrée
 * (fichier réécrit, journal), le témoin chargé par un <script> depuis une page locale et lu depuis
 * www.youtube.com, le journal, un autre fichier du même domaine pas servi par Trame. Puis Trame est
 * relancé avec « stricte » rechoisi : il doit le garder. Comparer avec l'ancienne version :
 *   TRAME_BINAIRE="%LOCALAPPDATA%\Programs\Trame\trame.exe" node outils/eprouver-temoin-youtube.mjs
 *
 * Usage : node outils/eprouver-temoin-youtube.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { lookup } from "node:dns/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19531);
const PORT_HTTP = 19533;
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-temoin-youtube-"));
const TEMOIN = "https://static.doubleclick.net/instream/ad_status.js";
const PAGE = `http://127.0.0.1:${PORT_HTTP}/`;

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

// Le DNS de ce PC filtre-t-il le domaine ? (sinon le témoin passerait même sans Trame)
try {
  const { address } = await lookup("static.doubleclick.net", { family: 4 });
  console.log(`      static.doubleclick.net -> ${address}${address === "0.0.0.0" ? " (filtré par le DNS : essai probant)" : ""}`);
} catch (e) {
  console.log(`      static.doubleclick.net introuvable (${e.code}) : essai probant`);
}

const serveur = createServer((req, res) => {
  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
  res.end(`<!doctype html><title>temoin</title><p>temoin</p>`);
});
await new Promise((r) => serveur.listen(PORT_HTTP, "127.0.0.1", r));

// Profil d'avant la 0.4.104 : « stricte » (l'ancien défaut), sans le drapeau `pistage_revu`.
// Saute-pub coupé, comme chez Clément et ses fils : rien d'autre ne touche à YouTube.
const fichierReglages = join(profil, "reglages.json");
writeFileSync(fichierReglages, JSON.stringify({ anti_pistage: "stricte", extensions_etat: { "saute-pub": false } }));
const lireReglages = () => JSON.parse(readFileSync(fichierReglages, "utf8").replace(/^﻿/, ""));
const lancer = () =>
  spawn(BINAIRE, [], {
    env: {
      ...process.env,
      TRAME_PROFIL: profil,
      TRAME_CACHEE: "1",
      TRAME_NAV: PAGE,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
    },
    stdio: "ignore",
  });
const arreter = async (e) => {
  try {
    execFileSync("taskkill", ["/PID", String(e.pid), "/T", "/F"], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
  await pause(2500);
};

const enfant = lancer();

// Charge une adresse par un <script>, comme le lecteur ; rend l'issue et google_ad_status.
const charger = (adresse) => `new Promise((fini) => {
  delete window.google_ad_status;
  const s = document.createElement("script");
  s.src = ${JSON.stringify(adresse)} + "?essai=" + Date.now();
  s.onload = () => fini({ issue: "lu", statut: window.google_ad_status ?? null });
  s.onerror = () => fini({ issue: "echec", statut: window.google_ad_status ?? null });
  setTimeout(() => fini({ issue: "delai", statut: null }), 8000);
  (document.head || document.documentElement).appendChild(s);
})`;

try {
  const cible = await attendreCible(PORT_CDP, `127.0.0.1:${PORT_HTTP}`);
  const page = await connecter(cible.webSocketDebuggerUrl);
  // Le premier onglet peut encore changer de document juste après son chargement : on attend
  // qu'il soit stable (même document, <head> présent) avant d'y poser des <script>.
  await page.attendre(`document.readyState === "complete" && !!document.head`, { delai: 15000 });
  await pause(2000);
  await page.attendre(`document.readyState === "complete" && !!document.head`, { delai: 15000 });

  const local = await page.evaluer(charger(TEMOIN));
  console.log(`      page locale : ${JSON.stringify(local)}`);
  ok(local.issue === "lu" && local.statut === 1, "page locale : le témoin se charge, google_ad_status = 1");

  const autre = await page.evaluer(charger("https://static.doubleclick.net/instream/autre-fichier.js"));
  console.log(`      autre fichier du domaine : ${JSON.stringify(autre)}`);
  ok(autre.statut === null, "un autre fichier du domaine n'est pas servi par Trame");

  // Depuis youtube.com (même origine que le lecteur) : YouTube impose les Trusted Types aux
  // <script>, on lit donc le témoin par fetch (Trame le sert avec Access-Control-Allow-Origin).
  await page.envoyer("Page.navigate", { url: "https://www.youtube.com/robots.txt" });
  await page.attendre(`location.hostname.endsWith("youtube.com") && document.readyState === "complete"`, { delai: 30000 });
  const lire = `fetch(${JSON.stringify(TEMOIN)} + "?essai=" + Date.now()).then((r) => r.text()).catch((e) => "erreur " + e.message)`;
  const yt = await page.evaluer(lire);
  console.log(`      depuis youtube.com : ${JSON.stringify(yt)}`);
  ok(yt.trim() === "window.google_ad_status = 1;", "depuis youtube.com : Trame rend le témoin à l'identique");
  page.fermer();
} catch (e) {
  ok(false, e.message);
}

const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");
const lignes = journal().split("\n").filter((l) => /temoin publicitaire/.test(l));
ok(lignes.length >= 2, `Trame note le témoin servi au journal (${lignes.length} fois)`);
for (const l of lignes.slice(-2)) console.log(`      ${l.trim()}`);
await arreter(enfant);

// Passage unique : « stricte » -> « équilibrée », écrit, dit au journal.
const apres = lireReglages();
console.log(`      reglages.json : anti_pistage=${apres.anti_pistage}, pistage_revu=${apres.pistage_revu}`);
ok(apres.anti_pistage === "equilibree" && apres.pistage_revu === true, "profil « stricte » passé une fois en équilibrée, fichier réécrit");
ok(/anti-pistage : stricte -> equilibree/.test(journal()), "le passage est noté au journal");
ok(/toast : .*Protection anti-pistage passée en « Équilibrée »/.test(journal()), "et dit à l'utilisateur (message au démarrage)");

// « Stricte » rechoisi ensuite : gardé au redémarrage suivant.
writeFileSync(fichierReglages, JSON.stringify({ ...apres, anti_pistage: "stricte" }));
const second = lancer();
try {
  await attendreCible(PORT_CDP, `127.0.0.1:${PORT_HTTP}`);
  await pause(2000);
} catch (e) {
  ok(false, `second démarrage : ${e.message}`);
}
await arreter(second);
ok(lireReglages().anti_pistage === "stricte", "« stricte » rechoisi après coup est gardé au redémarrage");
ok(/protection anti-pistage : stricte/.test(journal().split("Trame demarre").pop()), "le second démarrage applique bien « stricte »");

serveur.close();
try {
  if (!process.env.GARDER_PROFIL) rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
  else console.log(`      profil : ${profil}`);
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
