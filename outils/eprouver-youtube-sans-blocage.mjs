#!/usr/bin/env node
/**
 * Banc d'essai de la 0.4.105 « plus rien ne bloque la pub sur YouTube », sur le vrai binaire, en
 * fenêtre cachée (ne vole pas le focus), sur le vrai YouTube.
 *
 * Chez un fils de Clément (2026-11-29) : vidéos noires, « La lecture des vidéos est bloquée si le
 * bloqueur de publicité est activé ». Couper le saute-pub et les règles de pub du zappeur (livrées
 * par Trame jusqu'à la 0.4.104) a remis toutes les vidéos. Mesuré : `#masthead-ad` cache la
 * bannière de l'accueil, `ytd-companion-slot-renderer` l'encart à côté du lecteur pendant une pub.
 *
 * Part d'un profil d'avant : les 9 règles de pub allumées, une règle à soi, saute-pub sans choix
 * (donc allumé). Vérifie : passage unique (règles coupées, pas supprimées ; Shorts et règle à soi
 * gardées ; saute-pub coupé ; journal ; message), puis sur YouTube que ni la bannière de tête ni
 * l'encart à côté du lecteur ne sont cachés. Enfin, relancé avec le saute-pub et une règle
 * rallumés : Trame les garde.
 *
 * Usage : node outils/eprouver-youtube-sans-blocage.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19611);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-youtube-sans-blocage-"));
const VIDEO = "https://www.youtube.com/watch?v=z50dL6nqAik";

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

const regle = (domaine, selecteur, libelle) => ({ domaine, selecteur, libelle, actif: true });
const PUB = [
  ["youtube.com", "#masthead-ad"],
  ["youtube.com", "ytd-ad-slot-renderer"],
  ["youtube.com", "ytd-display-ad-renderer"],
  ["youtube.com", "ytd-promoted-sparkles-web-renderer"],
  ["youtube.com", "ytd-in-feed-ad-layout-renderer"],
  ["youtube.com", "ytd-companion-slot-renderer"],
  ["", "ins.adsbygoogle"],
  ["", '[id^="div-gpt-ad"]'],
  ["", '[class*="-ad-slot"]'],
];
const fichierZap = join(profil, "zap.json");
const fichierReglages = join(profil, "reglages.json");
writeFileSync(
  fichierZap,
  JSON.stringify([
    regle("youtube.com", "ytd-reel-shelf-renderer", "Etageres de Shorts"),
    ...PUB.map(([d, s]) => regle(d, s, "pub")),
    regle("exemple.fr", ".bandeau", "règle à soi"),
  ]),
);
// Paquet « YouTube sans Shorts » déjà proposé, comme dans un vrai profil : il n'ajoute rien.
writeFileSync(fichierReglages, JSON.stringify({ anti_pistage: "equilibree", pistage_revu: true, paquets_zap: ["youtube-sans-shorts"] }));
const lire = (f) => JSON.parse(readFileSync(f, "utf8").replace(/^﻿/, ""));
const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");

const lancer = (nav) =>
  spawn(BINAIRE, [], {
    env: {
      ...process.env,
      TRAME_PROFIL: profil,
      TRAME_CACHEE: "1",
      TRAME_NAV: nav,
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
// Affichage calculé des éléments d'un sélecteur (null : absent de la page).
const affichage = (s) => `(() => { const n = [...document.querySelectorAll(${JSON.stringify(s)})]; return n.length ? n.map((x) => getComputedStyle(x).display) : null; })()`;

const enfant = lancer("https://www.youtube.com/");
try {
  const page = await connecter((await attendreCible(PORT_CDP, "youtube.com")).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 30000 });
  // Bandeau de consentement d'un profil neuf : « Tout refuser », le choix le plus discret.
  await page.evaluer(`(() => { const b = [...document.querySelectorAll("button")].find((x) => /tout refuser|reject all/i.test(x.textContent)); if (b) b.click(); return !!b; })()`);
  await pause(6000);
  const banniere = await page.evaluer(affichage("#masthead-ad"));
  console.log(`      accueil, #masthead-ad : ${JSON.stringify(banniere)}`);
  ok(banniere === null || !banniere.includes("none"), "accueil : la bannière de pub de tête n'est pas cachée");

  await page.envoyer("Page.navigate", { url: VIDEO });
  await page.attendre(`location.href.includes("watch") && document.readyState === "complete"`, { delai: 30000 });
  let encart = null;
  let pub = false;
  for (let i = 0; i < 12 && encart === null; i++) {
    await pause(1000);
    pub = await page.evaluer(`!!document.querySelector(".html5-video-player.ad-showing")`);
    encart = await page.evaluer(affichage("ytd-companion-slot-renderer"));
  }
  console.log(`      lecture (pub en cours : ${pub}), encart à côté du lecteur : ${JSON.stringify(encart)}`);
  ok(encart === null || !encart.includes("none"), "lecture : l'encart de pub à côté du lecteur n'est pas caché");
  page.fermer();
} catch (e) {
  ok(false, e.message);
}
await arreter(enfant);

const zap = lire(fichierZap);
const reglages = lire(fichierReglages);
const pubAllumees = zap.filter((r) => PUB.some(([d, s]) => r.domaine === d && r.selecteur === s) && r.actif !== false);
console.log(`      zap.json : ${zap.length} règles, ${zap.filter((r) => r.actif !== false).length} allumées`);
// Les paquets livrés depuis (Anime-Sama, « YouTube sans encarts de pub » éteint) s'ajoutent : on ne
// compte que les règles du profil d'avant.
const avant = zap.filter((r) => !["anime-sama-sans-pub"].includes(r.paquet) && !(r.paquet === "youtube-sans-pub" && !PUB.some(([d, s]) => r.domaine === d && r.selecteur === s)));
ok(avant.length === PUB.length + 2, "aucune règle supprimée");
ok(pubAllumees.length === 0, "les 9 règles de pub sont coupées");
ok(zap.filter((r) => r.paquet === "youtube-sans-pub").every((r) => r.actif === false), "le paquet « YouTube sans encarts de pub » est livré éteint");
ok(avant.filter((r) => r.actif !== false).length === 2, "Shorts et règle à soi gardées allumées");
console.log(`      reglages.json : saute-pub=${reglages.extensions_etat?.["saute-pub"]}, pub_youtube_revue=${reglages.pub_youtube_revue}`);
ok(reglages.extensions_etat?.["saute-pub"] === false && reglages.pub_youtube_revue === true, "saute-pub coupé, passage noté");
ok(/pub YouTube : saute-pub coupe \(il etait allume\), 9 regle/.test(journal()), "le passage est noté au journal");
ok(/toast : .*Saute-pub et règles de pub du zappeur coupés/.test(journal()), "et dit à l'utilisateur (message au démarrage)");

// Rallumés après coup : gardés au redémarrage suivant.
writeFileSync(fichierReglages, JSON.stringify({ ...reglages, extensions_etat: { ...reglages.extensions_etat, "saute-pub": true } }));
writeFileSync(fichierZap, JSON.stringify(zap.map((r) => (r.selecteur === "#masthead-ad" ? { ...r, actif: true } : r))));
const second = lancer("https://www.youtube.com/robots.txt");
try {
  await attendreCible(PORT_CDP, "youtube.com");
  await pause(2500);
} catch (e) {
  ok(false, `second démarrage : ${e.message}`);
}
await arreter(second);
ok(lire(fichierReglages).extensions_etat?.["saute-pub"] === true, "saute-pub rallumé après coup : gardé");
ok(lire(fichierZap).find((r) => r.selecteur === "#masthead-ad")?.actif !== false, "règle rallumée après coup : gardée");
ok(/extension saute-pub : activee/.test(journal().split("Trame demarre").pop()), "le second démarrage allume bien le saute-pub");

try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
