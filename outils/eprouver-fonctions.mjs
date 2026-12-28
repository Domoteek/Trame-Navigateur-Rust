#!/usr/bin/env node
/**
 * Banc des FONCTIONS promises par la Notice : chaque bouton de la barre et du rail, chaque raccourci,
 * et le menu d'un onglet — vrais clics, vraies touches, vrai binaire en fenêtre cachée, sans réseau.
 *
 * Demande de Clément (2026-12-28) : « vérifie les fonctionnalités, la notice, et que tout fonctionne »,
 * après un bouton « … » qui ne répondait plus. Chaque geste est joué DEUX fois, un clic dans la page
 * entre les deux : c'est le second qui échouait. Un raccourci de la Notice que ce banc ne connaît
 * pas est un échec : la liste ne peut pas vieillir en silence.
 *
 * Pas joués ici : Ctrl+P (ouvre l'aperçu d'impression de Windows), F12 (version de développement), la
 * vidéo flottante (`eprouver-flottant.mjs`) et l'ouverture des liens (`eprouver-liens-a-cote.mjs`).
 *
 * Trois parties, chacune dans son Trame caché, en même temps (`--partie N` pour une seule).
 *
 * Usage : node outils/eprouver-fonctions.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const iPartie = process.argv.indexOf("--partie");
const PARTIE = iPartie >= 0 ? Number(process.argv[iPartie + 1]) : 0;
if (!PARTIE) {
  const codes = await Promise.all([1, 2, 3, 4].map((n) => new Promise((fini) => {
    const e = spawn(process.execPath, [process.argv[1], "--partie", String(n)], { stdio: ["ignore", "pipe", "inherit"], env: process.env });
    let sortie = "";
    e.stdout.on("data", (d) => { sortie += d; });
    e.on("close", (code) => { process.stdout.write(sortie); fini(code); });
  })));
  const rates = codes.filter((c) => c !== 0).length;
  console.log(rates ? `\nECHEC : ${rates} partie(s) sur 4` : "\nToutes les fonctions promises répondent.");
  process.exit(rates ? 1 : 0);
}
const PORT = Number(process.env.TRAME_PORT_ESSAI || 19591) + PARTIE * 10;
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-fonctions-"));
const site = (h) => `http://${h}.localhost:${PORT + 2}/`;
const NOTICE = new Function("window", `${readFileSync("ui/notice.js", "utf8")}; return window.NOTICE;`)({});

let echecs = 0;
const ok = (c, quoi) => { console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`); if (!c) echecs += 1; return c; };
/** `ok`, et sur un échec le déroulé de la barre (ouvertures, fermetures, focus, clics, états). */
const okBarre = async (c, quoi) => {
  // Le deroule du geste precedent reste dessous : c'est souvent lui qui explique l'echec.
  if (!ok(c, quoi)) console.log(`        ${JSON.stringify(await barre.evaluer("({ avant: window.__precedent, deroule: window.__deroule, menu: document.getElementById('menu-page').innerText.slice(0, 400), replies })"))}\n        journal : ${readFileSync(join(profil, "trame.log"), "utf8").split("\n").filter((l) => /panneau|toast/.test(l)).slice(-5).join(" | ")}`);
  await barre.evaluer("window.__precedent = window.__deroule, window.__deroule = [], true");
};
const DEROULE = `(() => {
  window.__deroule = [];
  window.__precedent = [];
  const noter = (...a) => window.__deroule.push([Math.round(performance.now()), ...a].join(" "));
  for (const f of ["ouvrirPanneau", "fermerPanneau", "rangerPanneau"]) {
    const vraie = window[f];
    window[f] = (...a) => { noter(f); return vraie(...a); };
  }
  const rendre = window.rendreBarre;
  window.rendreBarre = (s) => { noter("etat", s.panneau, s.panneauNumero, "ici", panneauOuvert, numeroPanneau); return rendre(s); };
  addEventListener("blur", () => noter("focus perdu"));
  addEventListener("focus", () => noter("focus retrouve"));
  for (const t of ["pointerdown", "click"]) addEventListener(t, (e) => noter(t, e.target.id || e.target.className || e.target.tagName, (e.target.textContent || "").trim().slice(0, 20)), true);
})(), true`;

const serveur = createServer((q, r) => { r.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
  r.end(`<!doctype html><title>${q.headers.host.split(".")[0]}</title><body style="height:3000px"><p>page du banc</p>`); });
await new Promise((r) => serveur.listen(PORT + 2, "127.0.0.1", r));
const enfant = spawn(BINAIRE, [], { stdio: "ignore", env: {
  ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", TRAME_NAV: site("un"),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-debugging-address=127.0.0.1`,
} });
const jusqua = async (f, ms = 5000) => {
  const fin = Date.now() + ms;
  while (Date.now() < fin) { try { const v = await f(); if (v) return v; } catch { /* page en cours de chargement */ } await pause(100); }
  return null;
};

let barre; let rail;
const etat = () => barre.evaluer(`({ actif: (etat.onglets.find((o) => o.actif) || {}).id, url: (etat.onglets.find((o) => o.actif) || {}).url || "", vue: etat.vue, extension: etat.panneauExtension,
  favoris: etat.voletFavoris, onglets: etat.onglets.map((o) => ({ id: o.id, url: o.url, eveille: o.eveille, fil: o.fil, fermeture: o.fermeture })),
  prives: etat.fils.filter((f) => f.prive).length })`);
const ipc = (m) => barre.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(m))}), true`);
const clic = async (cdp, x, y, bouton = "left") => {
  for (const type of ["mousePressed", "mouseReleased"])
    await cdp.envoyer("Input.dispatchMouseEvent", { type, x, y, button: bouton, buttons: type === "mousePressed" ? (bouton === "right" ? 2 : 1) : 0, clickCount: 1 });
};
const cliquer = async (cdp, selecteur, bouton) => {
  // Un menu qui vient de se deplier bouge encore : on attend deux mesures egales.
  let avant = "";
  const r = await jusqua(async () => {
    const m = await cdp.evaluer(`(() => { const e = ${selecteur}; if (!e) return null; e.scrollIntoView({ block: "nearest" });
      const b = e.getBoundingClientRect(); return b.width ? { x: b.left + b.width / 2, y: b.top + b.height / 2 } : null; })()`);
    const pose = JSON.stringify(m);
    const stable = m && pose === avant;
    avant = pose;
    return stable ? m : null;
  }, 3000);
  if (!r) return false;
  await clic(cdp, r.x, r.y, bouton);
  return true;
};
const id = (x) => `document.getElementById("${x}")`;
/** Une connexion à la page affichée ; `f` y travaille. */
const dansLaPage = async (f, contient) => {
  const url = contient || (await etat()).url;
  const c = await jusqua(async () => (await cibles(PORT)).find((t) => t.type === "page" && !t.url.includes("surface=") && t.url.startsWith(url)));
  if (!c) throw new Error(`page affichée introuvable : ${url}`);
  const p = await connecter(c.webSocketDebuggerUrl);
  try { return await f(p); } finally { p.fermer(); }
};
/** Un quart de seconde d'abord, comme une main : juste apres l'ouverture d'un menu, le clic arrivait a
 *  Trame AVANT l'annonce de cette ouverture (deux pages, deux files de messages). */
const clicDansLaPage = async () => { await pause(250); await dansLaPage((p) => clic(p, 250, 350)); await pause(350); };
const touche = async (cdp, [key, code, vk, modifiers = 0]) => {
  await cdp.envoyer("Input.dispatchKeyEvent", { type: "rawKeyDown", key, code, windowsVirtualKeyCode: vk, modifiers });
  await cdp.envoyer("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: vk, modifiers });
};
const SITE = "un.localhost";
/** Retour à un état connu : l'onglet 1 affiché, rien d'ouvert par-dessus. */
const remettre = async () => {
  const e = await etat();
  if (e.vue === "trame") { await ipc({ m: "trame" }); await pause(250); }
  if (e.favoris) await ipc({ m: "voletFavoris" });
  // `activer` referme aussi le panneau, plus tard : ne l'envoyer que s'il sert, et attendre la fin.
  if (e.actif !== 1 || e.vue === "trame") await ipc({ m: "activer", id: 1 });
  await jusqua(async () => (await etat()).actif === 1);
  await pause(250);
  await jusqua(() => barre.evaluer("!panneauOuvert && !etat.panneau"), 3000);
};
const affiche = (page) => async () => (await etat()).url.includes(page) || (await cibles(PORT)).some((t) => t.url.includes(page));
const fermerPage = async (page) => {
  for (const o of (await etat()).onglets.filter((x) => x.url.includes(page))) await ipc({ m: "fermer", id: o.id });
  await jusqua(async () => !(await affiche(page)()), 2500);
};
const panneau = (sel) => () => barre.evaluer(`!document.getElementById("panneau").hidden && (() => { const e = document.querySelector(${JSON.stringify(sel)}); return !!e && e.getBoundingClientRect().height > 60; })()`);
const PAGES = ["reglages.html", "historique.html", "telechargements.html", "aide.html", "nouveautes.html"];

try {
  await attendreCible(PORT, SITE);
  barre = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  rail = await connecter((await attendreCible(PORT, "surface=rail")).webSocketDebuggerUrl);
  await jusqua(() => barre.evaluer(`typeof etat !== "undefined" && !!etat && etat.onglets.length > 0`), 15000);
  await barre.evaluer(DEROULE);
  await pause(1500);
  for (const h of ["deux", "trois"]) { await ipc({ m: "nouvelOnglet", url: site(h) }); await attendreCible(PORT, `${h}.localhost`); }
  await pause(500);

  if (PARTIE === 1) {
  console.log("1. chaque bouton, deux fois, un clic dans la page entre les deux");
  const railVolet = () => rail.evaluer(`(() => { const v = document.getElementById("volet"); return !!v && !v.hidden; })()`);
  const boutons = [
    ["barre", "btn-page", "menu ⋯", panneau("#menu-page .menu-colonne")],
    ["barre", "btn-ext", "puzzle des extensions", panneau("#extensions .menu-colonne")],
    ["barre", "btn-favori", "étoile", panneau("#menu-commandes, .carte-favori")],
    ["barre", "btn-zap", "zappeur", async () => (await cibles(PORT)).some((t) => t.url.includes("zap.html")) && barre.evaluer(`document.getElementById("btn-zap").className`).then((c) => /on|sur|actif|ouvert/.test(c))],
    ["barre", "btn-aide", "Notice", affiche("aide.html"), "aide.html"],
    ["barre", "btn-dl", "téléchargements", affiche("telechargements.html"), "telechargements.html"],
    ["barre", "btn-reglages", "réglages", affiche("reglages.html"), "reglages.html"],
    ["rail", "btn-revue", "Revue", railVolet],
    ["rail", "btn-capsules", "Capsules", railVolet],
  ];
  for (const [surface, bouton, nom, effet, page] of boutons) {
    for (const fois of [1, 2]) {
      await remettre();
      if (page) await fermerPage(page);
      await cliquer(surface === "barre" ? barre : rail, id(bouton));
      await okBarre(await jusqua(effet, 3500), `${nom}, clic ${fois}`);
      if (page) { await remettre(); await fermerPage(page); } else if (bouton === "btn-zap") { await cliquer(barre, id(bouton)); await pause(400); }
      else if (surface === "rail") { await cliquer(rail, id(bouton)); await pause(300); }
      await clicDansLaPage();
    }
  }
  await remettre();
  for (const [bouton, nom, zone] of [
    ["btn-page", "menu ⋯", "menu-page"], ["btn-ext", "puzzle", "extensions"], ["btn-page", "menu ⋯", "menu-page"],
    ["btn-favori", "étoile", "menu-commandes"], ["btn-ext", "puzzle", "extensions"],
  ]) {
    await cliquer(barre, id(bouton));
    await pause(500);
    const vus = await barre.evaluer(`document.getElementById("panneau").hidden ? [] : ["resultats", "extensions", "menu-page", "menu-commandes", "calque-raccourcis"].filter((z) => !document.getElementById(z).hidden)`);
    await okBarre(vus.join() === zone, `d'un menu à l'autre → ${nom}, seul (${vus.join(" + ") || "rien"})`);
  }
  await clicDansLaPage();
  for (const [bouton, nom, avant, apres] of [
    ["btn-nouvel", "nouvel onglet", async () => (await etat()).onglets.length, (a, b) => b === a + 1],
    ["btn-trame-vue", "vue Trame", async () => (await etat()).vue, (a, b) => b === "trame"],
    ["btn-recents", "récents", () => rail.evaluer(`document.getElementById("fils").innerHTML.length + ":" + document.getElementById("btn-recents").className`), (a, b) => a !== b],
    ["btn-rail", "replier le rail", () => rail.evaluer("innerWidth"), (a, b) => b < a / 2],
    ["btn-prive", "privé", async () => (await etat()).prives, (a, b) => b === a + 1],
  ]) {
    await remettre();
    const a = await avant();
    await cliquer(rail, id(bouton));
    await okBarre(await jusqua(async () => apres(a, await avant())), `rail : ${nom}`);
    if (["btn-recents", "btn-rail"].includes(bouton)) {
      await cliquer(rail, id(bouton));
      await okBarre(await jusqua(async () => (await avant()) === a), `rail : ${nom}, et retour`);
    }
  }

  }

  const compte = async () => (await etat()).onglets.length;
  const change = (lire, test) => { let a; return { avant: async () => { a = await lire(); }, effet: async () => test(a, await lire()) }; };
  const largeur = () => dansLaPage((p) => p.evaluer("innerWidth"));
  const marque = { avant: () => dansLaPage((p) => p.evaluer("window.__marque = 1, true")), effet: () => dansLaPage((p) => p.evaluer(`window.__marque !== 1 && document.readyState === "complete"`)) };
  const ouvre = (page) => ({ avant: () => fermerPage(page), effet: affiche(page) });
  const GESTES = {
    "Ctrl+T": [["t", "KeyT", 84, 2], change(compte, (a, b) => b === a + 1)],
    "Ctrl+W": [["w", "KeyW", 87, 2], change(compte, (a, b) => b === a - 1), "jetable"],
    "Ctrl+Maj+T": [["T", "KeyT", 84, 10], change(compte, (a, b) => b === a + 1)],
    "Ctrl+Tab": [["Tab", "Tab", 9, 2], change(async () => (await etat()).actif, (a, b) => a !== b)],
    "Ctrl+1…9": [["2", "Digit2", 50, 2], change(async () => (await etat()).actif, (a, b) => a !== b)],
    "Ctrl+Maj+N": [["N", "KeyN", 78, 10], change(async () => (await etat()).onglets.length + (await etat()).prives, (a, b) => b > a)],
    "Ctrl+Maj+F": [["F", "KeyF", 70, 10], { effet: () => rail.evaluer(`document.activeElement === document.getElementById("filtre-rail-champ")`) }],
    "Ctrl+R / F5": [["F5", "F5", 116], marque],
    "Ctrl+F5 / Ctrl+Maj+R": [["F5", "F5", 116, 2], marque],
    "Ctrl+D": [["d", "KeyD", 68, 2], { effet: () => barre.evaluer(`!!carteFavoriOuverte && !document.getElementById("panneau").hidden`) }],
    "Ctrl+Maj+O": [["O", "KeyO", 79, 10], { effet: async () => (await etat()).favoris }],
    "Ctrl+ + / -": [["+", "NumpadAdd", 107, 2], change(largeur, (a, b) => b < a)],
    "Ctrl+0": [["0", "Digit0", 48, 2], change(largeur, (a, b) => b > a)],
    "Ctrl+K / Ctrl+L": [["k", "KeyK", 75, 2], { effet: () => barre.evaluer(`document.activeElement === document.getElementById("couture")`) }],
    "Ctrl+Espace": [[" ", "Space", 32, 2], { effet: async () => (await etat()).vue === "trame" }],
    "Ctrl+B": [["b", "KeyB", 66, 2], change(() => rail.evaluer("innerWidth"), (a, b) => b < a / 2), "deuxFois"],
    "Ctrl+,": [[",", "Comma", 188, 2], ouvre("reglages.html")],
    "Ctrl+H": [["h", "KeyH", 72, 2], ouvre("historique.html")],
    "Ctrl+J": [["j", "KeyJ", 74, 2], ouvre("telechargements.html")],
    "F1": [["F1", "F1", 112], ouvre("aide.html")],
    "Ctrl+/": [["/", "Slash", 191, 2], { effet: panneau("#calque-raccourcis") }],
  };
  // Raccourcis de la Notice joués ailleurs, ou impossibles à jouer sans déranger.
  const AILLEURS = new Set(["Échap", "Ctrl+F", "Ctrl+P", "F12"]);
  if (PARTIE === 2) {
  console.log("2. chaque raccourci de la Notice, depuis la page");
  for (const r of NOTICE.raccourcis.filter((x) => x.action)) {
    if (!GESTES[r.touche] && !AILLEURS.has(r.touche)) ok(false, `raccourci de la Notice inconnu de ce banc : ${r.touche}`);
  }
  // Ctrl+0 suit Ctrl++ : il remet la largeur. Ctrl+Maj+T suit Ctrl+W : il rouvre ce qu'il a fermé.
  for (const [nom, [t, { avant, effet }, special]] of Object.entries(GESTES)) {
    await remettre();
    if (special === "jetable") { await ipc({ m: "nouvelOnglet", url: site("jetable") }); await jusqua(async () => (await etat()).url.includes("jetable")); await pause(600); }
    if (avant) await avant();
    await dansLaPage((p) => touche(p, t));
    await okBarre(await jusqua(effet, 4000), `${nom} depuis la page`);
    if (special === "deuxFois") { await dansLaPage((p) => touche(p, t)); await pause(500); }
    await pause(200);
    await clicDansLaPage().catch(() => {});
  }
  }

  if (PARTIE === 3) {
  console.log("3. les mêmes, quand le clavier est dans la barre ou le rail");
  for (const [surface, cdp] of [["la barre", barre], ["le rail", rail]]) {
    for (const nom of ["Ctrl+T", "Ctrl+D", "Ctrl+K / Ctrl+L", "Ctrl+H", "F1", "Ctrl+/"]) {
      const [t, { avant, effet }] = GESTES[nom];
      await remettre();
      if (avant) await avant();
      await touche(cdp, t);
      await okBarre(await jusqua(effet, 4000), `${nom} depuis ${surface}`);
      await pause(200);
      await clicDansLaPage().catch(() => {});
    }
  }

  }

  if (PARTIE === 4) {
  console.log("4. clic droit sur un onglet endormi : rendez-vous, fermeture, côte à côte");
  await remettre();
  for (const p of PAGES) await fermerPage(p);
  const dormeur = (await etat()).onglets.find((o) => o.url.includes("deux.localhost")).id;
  const menu = async (ligne) => {
    await ipc({ m: "panneau", open: false });
    await jusqua(() => barre.evaluer("!panneauOuvert && !etat.panneau"), 3000);
    await rail.evaluer(`(() => { const t = [...document.querySelectorAll(".fil.replie")]; t.forEach((f) => f.querySelector("button, .fil-tete")?.click()); })(), true`);
    const vu = await cliquer(rail, `document.querySelector('.onglet[data-onglet="${dormeur}"], .onglet[data-id="${dormeur}"]') || [...document.querySelectorAll(".onglet")].find((o) => o.textContent.includes("deux"))`, "right");
    await jusqua(panneau("#menu-page .menu-colonne"));
    if (vu && ligne) { await cliquer(barre, `document.querySelector("#menu-page .menu-ligne.${ligne} .menu-principal")`); await pause(400); }
    return vu;
  };
  const puce = (texte, rang = 0) => cliquer(barre, `[...document.querySelectorAll("#menu-page .puce")].filter((x) => x.textContent.startsWith("${texte}"))[${rang}]`);
  await ipc({ m: "endormir", id: dormeur });
  await jusqua(async () => (await etat()).onglets.find((o) => o.id === dormeur)?.eveille === false);
  await okBarre(await menu("rdv"), "le menu s'ouvre sur l'onglet endormi");
  await puce("Dans 3 h");
  await okBarre(await jusqua(async () => (await etat()).onglets.find((o) => o.id === dormeur)?.fermeture > Date.now() + 2.9 * 3600e3), "« Fermer tout seul → Dans 3 h » est programmé");
  await menu("rdv");
  await puce("Annuler");
  await okBarre(await jusqua(async () => !(await etat()).onglets.find((o) => o.id === dormeur)?.fermeture), "« Annuler » retire la fermeture");
  await menu("plus");
  await cliquer(barre, `[...document.querySelectorAll("#menu-page .menu-principal")].find((x) => x.textContent.includes("À droite"))`);
  await okBarre(await jusqua(() => barre.evaluer(`!!(etat.carnet && etat.carnet.cote && etat.carnet.cote.affiche && etat.carnet.cote.droite === ${dormeur})`)), "« À droite » met l'onglet cliqué à côté de la page");
  await ipc({ m: "coteFermer" });
  await remettre();
  await menu("rdv");
  await puce("Dans 1 h");
  await okBarre(await jusqua(() => rail.evaluer(`document.body.textContent.includes("1 onglet en rendez-vous")`)), "« Dans 1 h » : l'onglet attend, le rail le dit");
  await okBarre((await etat()).actif === 1, "sans changer la page affichée");
  }
} catch (e) {
  ok(false, e.stack.split("\n").slice(0, 3).join(" "));
}
barre?.fermer(); rail?.fermer();
try { execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" }); } catch { /* deja parti */ }
serveur.close();
await pause(1200);
try { rmSync(profil, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 }); } catch { console.log(`      (profil gardé : ${profil})`); }
process.exit(echecs ? 1 : 0);
