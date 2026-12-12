#!/usr/bin/env node
/**
 * Banc d'essai des Nouveautés (variantes 1, 4 et 6 de docs/maquettes/nouveautes.html), sur le
 * vrai binaire : Trame caché, profils jetables, notes GitHub remplacées par un fichier local
 * (`TRAME_NOUVEAUTES_SOURCE`, même forme que l'API des releases).
 *
 * A. Après une mise à jour : un premier démarrage écrit reglages.json, on y remet une
 *    `version_vue` plus ancienne, on relance. Attendu :
 *      - la carte « Trame est à jour : X » dans l'onglet affiché, avec le titre de la version ;
 *      - une page web qui imite son bouton (message sans le jeton) n'ouvre rien ;
 *      - un VRAI clic sur « Voir les nouveautés » ouvre la page Nouveautés, qui montre les
 *        versions (la plus récente ouverte, pastille « installée ») ;
 *      - la copie `nouveautes.json` est écrite dans le profil.
 * B. Proposition de mise à jour (`TRAME_SONDE_MAJ`, aucun téléchargement) : le popup résume les
 *    versions manquées, et un vrai clic sur « Tout lire… » ouvre la page (pastille « disponible »).
 *
 * Usage : node outils/eprouver-nouveautes.mjs   (TRAME_BINAIRE=… pour un autre binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19541);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const ACTUELLE = /^version = "([^"]+)"/m.exec(readFileSync("Cargo.toml", "utf8"))[1];
const [maj, min, cor] = ACTUELLE.split(".").map(Number);
const v = (d) => `${maj}.${min}.${cor + d}`;

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

// Les « releases » : deux plus récentes que l'installée, l'installée, une plus ancienne, un brouillon.
const travail = mkdtempSync(join(tmpdir(), "trame-nouveautes-"));
const SOURCE = join(travail, "releases.json");
const release = (d, titre, corps, extra = {}) => ({
  tag_name: `v${v(d)}`, name: `Trame ${v(d)} — ${titre}`, published_at: `2026-12-0${4 + d}T10:00:00Z`,
  body: corps, html_url: `https://github.com/Domoteek/Trame-Navigateur-Rust/releases/tag/v${v(d)}`, draft: false, prerelease: false, ...extra,
});
writeFileSync(SOURCE, JSON.stringify([
  release(3, "brouillon jamais publié", "x", { draft: true }),
  release(2, "la version d'après-demain", "## Encore mieux\n- **un** point\n- un `code`"),
  release(1, "la version de demain", "## Mieux\n- un point"),
  release(0, "la version installée", "## Ce qui a changé\n- une liste\n- **en gras**\n\nUn paragraphe <b>pas du HTML</b>."),
  release(-1, "la version d'avant", "## Avant\n- ancien point"),
]));

const serveur = http.createServer((req, res) => {
  res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  res.end(`<!doctype html><title>site</title><body style="background:#fff;color:#222;font:16px serif"><h1>Un site</h1><p>Le texte d'un site quelconque.</p></body>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const SITE = `http://127.0.0.1:${serveur.address().port}/site`;

function lancer(profil, env = {}) {
  return spawn(BINAIRE, [], {
    env: {
      ...process.env,
      TRAME_PROFIL: profil,
      TRAME_CACHEE: "1",
      TRAME_NOUVEAUTES_SOURCE: SOURCE,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP}`,
      ...env,
    },
    stdio: "ignore",
  });
}
// Un Trame caché ignore `taskkill` sans /F.
const tuer = (e) => {
  try {
    execFileSync("taskkill", ["/F", "/T", "/PID", String(e.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};
async function portLibre() {
  for (let i = 0; i < 30 && (await cibles(PORT_CDP)).length; i++) await pause(500);
}
async function barre() {
  const b = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await b.envoyer("Runtime.enable");
  // La cible existe avant son document : attendre que la Couture soit là, et que l'hôte ait
  // poussé un premier état (sinon la saisie part avant que Trame sache quel onglet est affiché).
  for (let i = 0; i < 60; i++) {
    const pret = await b.evaluer(`!!document.getElementById("couture") && !!(window.trame && document.body)`).catch(() => false);
    if (pret) break;
    await pause(250);
  }
  await pause(800);
  return b;
}
async function aller(b, url) {
  await b.evaluer(`(() => {
    const c = document.getElementById("couture");
    c.focus();
    c.value = ${JSON.stringify(url)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: false, bubbles: true, cancelable: true }));
  })()`);
}
/** Navigue puis attend la page ; jusqu'à trois essais. Juste après le lancement, l'onglet
 *  affiché n'est pas toujours prêt et la première saisie de la Couture se perdait (une fois sur
 *  deux le 2026-12-12 : `site` restait null en partie B). */
async function allerEtAttendre(b, url, fragment) {
  for (let essai = 0; essai < 3; essai++) {
    await aller(b, url);
    const p = await page(fragment, 10000);
    if (p) return p;
  }
  return null;
}
async function page(fragment, delai = 15000) {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    const c = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes(fragment));
    if (c) {
      const p = await connecter(c.webSocketDebuggerUrl);
      await p.envoyer("Runtime.enable");
      return p;
    }
    await pause(400);
  }
  return null;
}
/** Un vrai clic (Input du moteur) au centre de l'élément trouvé par `expr`. */
async function cliquer(p, expr) {
  const coin = await p.evaluer(`(() => { const e = ${expr}; if (!e) return null; const r = e.getBoundingClientRect(); return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) }; })()`);
  if (!coin) return false;
  for (const type of ["mousePressed", "mouseReleased"]) {
    await p.envoyer("Input.dispatchMouseEvent", { type, x: coin.x, y: coin.y, button: "left", clickCount: 1 });
  }
  return true;
}
const LIRE_PAGE = `(() => {
  const d = [...document.querySelectorAll("details.version")];
  return {
    versions: d.map((x) => x.dataset.version),
    ouverte: d.filter((x) => x.open).map((x) => x.dataset.version),
    installee: [...document.querySelectorAll(".pastille.installee")].map((x) => x.closest("details").dataset.version),
    dispo: [...document.querySelectorAll(".pastille.dispo")].map((x) => x.closest("details").dataset.version),
    titres: d.map((x) => x.querySelector(".titre").textContent),
    gras: [...document.querySelectorAll(".notes strong")].map((x) => x.textContent),
    html: document.querySelectorAll(".notes b").length,
    chapo: document.getElementById("chapo").textContent,
  };
})()`;

let enfant = null;
try {
  // ---------------------------------------------------------------- A. après une mise à jour
  console.log(`\nA. carte « Trame est à jour » (version ${ACTUELLE}, profil vu en ${v(-1)})`);
  const profilA = join(travail, "profil-a");
  enfant = lancer(profilA);
  await barre();
  await pause(4000);
  tuer(enfant);
  await portLibre();
  const fichier = join(profilA, "reglages.json");
  const reglages = JSON.parse(readFileSync(fichier, "utf8").replace(/^﻿/, ""));
  ok(reglages.version_vue === ACTUELLE, `premier démarrage : version_vue = ${reglages.version_vue}`);
  reglages.version_vue = v(-1);
  writeFileSync(fichier, JSON.stringify(reglages));

  enfant = lancer(profilA);
  let b = await barre();
  let site = await allerEtAttendre(b, SITE, "/site");
  // La carte se pose 5 s après le démarrage, une fois les notes lues.
  let carte = null;
  for (let i = 0; i < 30 && !carte; i++) {
    carte = await site.evaluer(`(() => { const c = document.getElementById("trame-carte-a-jour"); return c ? c.textContent : null; })()`);
    if (!carte) await pause(500);
  }
  console.log("   carte :", JSON.stringify(carte));
  ok(!!carte && carte.includes(`Trame est à jour : ${ACTUELLE}`), "la carte annonce la version installée");
  ok(!!carte && carte.includes("La version installée"), "… avec le titre de ses notes");

  // Une page qui imite le bouton, sans le jeton : rien ne s'ouvre.
  await site.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "nouveautesVoir" })); true`);
  await pause(2500);
  ok(!(await cibles(PORT_CDP)).some((t) => t.url.includes("nouveautes.html")), "une page sans le jeton n'ouvre pas les Nouveautés");

  ok(await cliquer(site, `[...document.querySelectorAll("#trame-carte-a-jour button")].find((x) => /nouveautés/.test(x.textContent))`), "vrai clic sur « Voir les nouveautés »");
  site.fermer();
  let n = await page("nouveautes.html");
  ok(!!n, "la page Nouveautés s'ouvre");
  if (n) {
    await pause(1500);
    const l = await n.evaluer(LIRE_PAGE);
    console.log("   page :", JSON.stringify(l));
    ok(l.versions.join() === [v(2), v(1), v(0), v(-1)].join(), "toutes les versions publiées, plus récente d'abord, brouillon écarté");
    ok(l.ouverte.join() === v(2), "la plus récente est dépliée");
    ok(l.installee.join() === ACTUELLE, "pastille « installée » sur la bonne version");
    ok(l.titres[2] === "La version installée", "titres courts (sans « Trame X — »), majuscule initiale");
    ok(l.gras.includes("en gras") && l.html === 0, "Markdown mis en forme, HTML des notes jamais interprété");
    ok(/GitHub/.test(l.chapo), "la source est dite");
    n.fermer();
  }
  ok(existsSync(join(profilA, "nouveautes.json")), "copie nouveautes.json écrite dans le profil");
  tuer(enfant);
  await portLibre();

  // ---------------------------------------------------------------- B. proposition de mise à jour
  console.log(`\nB. proposition de mise à jour vers ${v(2)} (sonde, rien n'est téléchargé)`);
  enfant = lancer(join(travail, "profil-b"), { TRAME_SONDE_MAJ: v(2) });
  b = await barre();
  site = await allerEtAttendre(b, SITE, "/site");
  let popup = null;
  for (let i = 0; i < 40 && !popup; i++) {
    popup = await site.evaluer(`(() => { const c = document.getElementById("trame-popup-maj"); return c ? { texte: c.textContent, lignes: [...c.querySelectorAll("li")].map((x) => x.textContent) } : null; })()`);
    if (!popup) await pause(500);
  }
  console.log("   popup :", JSON.stringify(popup));
  ok(!!popup && popup.texte.includes(`Trame ${v(2)}`), "le popup propose la version");
  ok(!!popup && popup.lignes.join(" | ") === `${v(2)} — La version d'après-demain | ${v(1)} — La version de demain`, "il résume les versions manquées, plus récente d'abord");
  ok(await cliquer(site, `[...document.querySelectorAll("#trame-popup-maj a")].find((x) => /Tout lire/.test(x.textContent))`), "vrai clic sur « Tout lire… »");
  site.fermer();
  n = await page("nouveautes.html");
  ok(!!n, "la page Nouveautés s'ouvre");
  if (n) {
    await pause(1500);
    const l = await n.evaluer(LIRE_PAGE);
    ok(l.dispo.join() === v(2), "pastille « disponible » sur la version proposée");
    n.fermer();
  }
} finally {
  if (enfant) tuer(enfant);
  serveur.close();
  await pause(800);
  try {
    rmSync(travail, { recursive: true, force: true });
  } catch {
    /* profil encore verrouille : il restera dans Temp */
  }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout est bon");
process.exit(echecs ? 1 : 0);
