#!/usr/bin/env node
/**
 * Banc d'essai du zappeur « en clair » (2026-12-07, variantes 1, 2, 4 et points 5 à 8 de
 * docs/maquettes/masquer.html), sur le vrai binaire, en Trame cachée, sur une page locale.
 *
 * Constat de Clément : le panneau montrait des codes illisibles, et ses règles choisies au clic
 * portaient le titre d'une vidéo (« Skincare Time… ») alors qu'elles visaient « le 2e rayon ».
 *
 * Vérifie :
 *  8. une ancienne règle repérée par position est renommée une fois (« Bloc en 2e position
 *     (contenait « Skincare Time » lors du choix) »), sans être coupée ;
 *  5. choisir au VRAI clic le 2e rayon « Jeux intégrés » donne un repère par TITRE (pas de
 *     position) : le rayon reste caché quand la page change l'ordre, les autres restent visibles ;
 *  6. son nom dit ce que c'est (« Rayon « Jeux intégrés » ») ;
 *  7. une vignette JPEG est écrite dans zap-apercus/ et servie au panneau ;
 *  2. survoler la règle dans le panneau montre le rayon entouré, puis le recache ;
 *  4. fiche : « cette page » limite la règle au chemin (la page change de chemin sans recharger :
 *     le rayon revient, puis se recache au retour) ; « Rechoisir » vise un autre rayon sans créer
 *     de règle.
 *
 * Usage : node outils/eprouver-zap-clair.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI ; le dossier ui/
 *         doit être à côté du binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, existsSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19658);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-zap-clair-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};
const lireJson = (f) => JSON.parse(readFileSync(join(profil, f), "utf8").replace(/^﻿/, ""));
const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");

// Une page d'accueil a trois rayons titres, comme celle de YouTube.
const PAGE = `<!doctype html><html lang="fr"><head><meta charset="utf-8"><title>Accueil</title>
<style>body{font-family:sans-serif;margin:0;padding:20px;background:#fff}
section.rayon{padding:24px;margin:0 0 16px;background:#eef;border-radius:8px}
.cartes{display:flex;gap:8px}.cartes i{display:block;width:120px;height:68px;background:#99c}</style></head>
<body><div id="grille">
<section class="rayon" data-essai="r1"><h2>Recommandé pour toi</h2><div class="cartes"><i></i><i></i><i></i></div></section>
<section class="rayon" data-essai="r2"><h2>Jeux intégrés</h2><div class="cartes"><i></i><i></i><i></i></div></section>
<section class="rayon" data-essai="r3"><h2>Nouveautés</h2><div class="cartes"><i></i><i></i><i></i></div></section>
</div></body></html>`;
const serveur = http.createServer((_, rep) => {
  rep.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  rep.end(PAGE);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const ADRESSE = `http://127.0.0.1:${serveur.address().port}/`;

// Profil d'avant la 0.4.121 : une regle choisie par position, au nom fige.
writeFileSync(join(profil, "zap.json"), JSON.stringify([
  { domaine: "127.0.0.1", selecteur: "section.rayon:nth-of-type(3)", libelle: "Skincare Time", actif: false },
]));
writeFileSync(join(profil, "reglages.json"), JSON.stringify({
  anti_pistage: "equilibree", pistage_revu: true, pub_youtube_revue: true, zap_noms_revus: false,
  paquets_zap: ["anime-sama-sans-pub", "youtube-sans-pub", "youtube-sans-shorts"],
}));

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: ADRESSE,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

const souris = async (p, x, y, clic = true) => {
  await p.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
  await pause(150);
  if (!clic) return;
  await p.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
  await p.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
};
// Choisit au vrai clic le rayon `id` (dans sa marge, pour viser la section elle-meme), puis
// l'entree du menu qui commence par `entree`.
const choisir = async (page, id, entree) => {
  const r = await page.evaluer(`(()=>{const b=document.querySelector('[data-essai="${id}"]').getBoundingClientRect(); return {x:b.left+8, y:b.top+8}})()`);
  await souris(page, r.x, r.y, false);
  await souris(page, r.x + 2, r.y + 2, true);
  await pause(300);
  const bouton = await page.evaluer(`(()=>{const b=[...document.querySelectorAll('[data-trame-ui] button')].find(x=>x.textContent.startsWith(${JSON.stringify(entree)})); if(!b) return null; const q=b.getBoundingClientRect(); return {x:q.left+q.width/2, y:q.top+q.height/2, t:b.textContent}})()`);
  if (!bouton) return null;
  await souris(page, bouton.x, bouton.y, true);
  return bouton.t;
};
const visibles = (page) => page.evaluer(`["r1","r2","r3"].map(id => getComputedStyle(document.querySelector('[data-essai="' + id + '"]')).display !== "none")`);

try {
  const page = await connecter((await attendreCible(PORT_CDP, ADRESSE)).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 20000 });
  await pause(2500);

  console.log("\n8. Ancienne règle repérée par position");
  const avant = lireJson("zap.json")[0];
  console.log(`      nom : ${avant.libelle}`);
  ok(avant.libelle === "Bloc en 3e position (contenait « Skincare Time » lors du choix)", "renommée pour dire ce qu'elle vise");
  ok(avant.actif === false && avant.selecteur === "section.rayon:nth-of-type(3)", "ni coupée ni rallumée, repère inchangé");
  ok(lireJson("reglages.json").zap_noms_revus === true, "passage unique noté");

  console.log("\n5-7. Choisir le 2e rayon au vrai clic");
  // Le panneau, ouvert comme par le bouton de la barre.
  const barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zap" })); true`);
  const panneau = await connecter((await attendreCible(PORT_CDP, "zap.html")).webSocketDebuggerUrl);
  await panneau.attendre(`!!document.querySelector("#liste .section")`, { delai: 10000 });
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapChoisir" })); true`);
  await pause(800);
  const entree = await choisir(page, "r2", "Masquer celui-ci");
  console.log(`      menu : ${entree}`);
  ok(entree && entree.includes("repéré par son titre"), "« celui-ci » se repère par son titre, pas par sa position");
  await pause(2500);
  const regles = lireJson("zap.json");
  const jeu = regles.find((r) => r.titre === "Jeux intégrés");
  console.log(`      règle : ${JSON.stringify({ selecteur: jeu?.selecteur, titre: jeu?.titre, libelle: jeu?.libelle, apercu: jeu?.apercu })}`);
  ok(jeu && !/nth-/.test(jeu.selecteur), "repère sans position");
  ok(jeu && jeu.libelle === "Rayon « Jeux intégrés »", "nom lisible");
  const fichier = jeu?.apercu ? join(profil, "zap-apercus", jeu.apercu) : "";
  const jpeg = fichier && existsSync(fichier) ? readFileSync(fichier) : null;
  ok(jpeg && jpeg[0] === 0xff && jpeg[1] === 0xd8 && jpeg.length > 500, `vignette JPEG écrite (${jpeg ? jpeg.length : 0} octets)`);
  ok(JSON.stringify(await visibles(page)) === "[true,false,true]", "seul le rayon « Jeux intégrés » est caché");
  await page.evaluer(`document.getElementById("grille").prepend(document.querySelector('[data-essai="r2"]')); true`);
  await pause(1500);
  ok(JSON.stringify(await visibles(page)) === "[true,false,true]", "la page change l'ordre : c'est toujours lui qui est caché");

  const index = regles.indexOf(jeu);
  await panneau.attendre(`!!document.querySelector('.regle[data-index="${index}"]')`, { delai: 5000 });
  const ligne = await panneau.evaluer(`(()=>{const l=document.querySelector('.regle[data-index="${index}"]'); return {nom:l.querySelector('.nom').textContent, etat:l.querySelector('.etat').textContent, img:(l.querySelector('.apercu img')||{}).src||'', section:l.closest('.section').querySelector('.titre-section').textContent}})()`);
  console.log(`      panneau : ${JSON.stringify(ligne)}`);
  ok(ligne.section.startsWith("Cachés sur cette page") && /1 caché ici/.test(ligne.etat), "le panneau la range dans « Cachés sur cette page », avec son compte");
  const image = await panneau.evaluer(`(async()=>{const r=await fetch(${JSON.stringify(ligne.img)}); return r.ok && (await r.blob()).type})()`);
  ok(image === "image/jpeg", `la vignette est servie au panneau (${image})`);
  // TRAME_CAPTURE=<dossier> : captures du vrai panneau (liste, puis fiche) pour les montrer.
  if (process.env.TRAME_CAPTURE) {
    const capturer = async (nom) => writeFileSync(join(process.env.TRAME_CAPTURE, nom), Buffer.from((await panneau.envoyer("Page.captureScreenshot", { format: "png" })).data, "base64"));
    await panneau.evaluer(`document.querySelectorAll('.titre-section.pliable').forEach(t => t.closest('.section').classList.contains('pliee') && t.click()); true`);
    await pause(400);
    await capturer("panneau-liste.png");
    await panneau.evaluer(`document.querySelector('.regle[data-index="${index}"] .nom').click(); true`);
    await pause(500);
    await capturer("panneau-fiche.png");
    await panneau.evaluer(`document.querySelector('#fiche .retour').click(); true`);
    await pause(300);
  }

  console.log("\n2. Survol dans le panneau");
  const pos = await panneau.evaluer(`(()=>{const b=document.querySelector('.regle[data-index="${index}"] .nom').getBoundingClientRect(); return {x:b.left+10, y:b.top+5}})()`);
  await souris(panneau, pos.x, pos.y, false);
  await pause(600);
  const survol = await page.evaluer(`(()=>{const s=getComputedStyle(document.querySelector('[data-essai="r2"]')); return {vu: s.display !== "none", contour: s.outlineStyle}})()`);
  ok(survol.vu && survol.contour === "solid", `survolée : le rayon réapparaît, entouré (${JSON.stringify(survol)})`);
  await souris(panneau, 2, 2, false);
  await pause(600);
  ok(!(await visibles(page))[1], "survol fini : recaché");

  console.log("\n4. Fiche : cette page seulement, puis rechoisir");
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapModifier", index: ${index}, portee: "page", chemin: "/" })); true`);
  await pause(1200);
  ok(lireJson("zap.json")[index].chemin === "/", "portée « cette page » enregistrée");
  await page.evaluer(`history.pushState({}, "", "/autre"); document.body.appendChild(document.createElement("span")); true`);
  await pause(1500);
  ok((await visibles(page))[1], "autre page (sans rechargement) : le rayon revient");
  await page.evaluer(`history.pushState({}, "", "/"); document.body.appendChild(document.createElement("span")); true`);
  await pause(1500);
  ok(!(await visibles(page))[1], "retour à la page : recaché");

  const nombre = lireJson("zap.json").length;
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapRechoisir", index: ${index} })); true`);
  await pause(800);
  const entree2 = await choisir(page, "r3", "Viser celui-ci");
  console.log(`      menu : ${entree2}`);
  await pause(2500);
  const apres = lireJson("zap.json");
  ok(apres.length === nombre, "aucune règle de plus");
  ok(apres[index].titre === "Nouveautés" && apres[index].chemin === "/", "la même règle vise maintenant « Nouveautés », portée gardée");
  ok(JSON.stringify(await visibles(page)) === "[true,true,false]", "« Jeux intégrés » revient, « Nouveautés » est caché");
  ok(!existsSync(fichier) && readdirSync(join(profil, "zap-apercus")).length === 1, "l'ancienne vignette est remplacée, pas accumulée");

  console.log("\nAnnuler la dernière : coupure et préréglage (0.4.122)");
  const etatDe = () => lireJson("zap.json")[index].actif;
  await page.evaluer(`window.__marqueEssai = 1; true`);
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapBasculer", index: ${index} })); true`);
  await pause(1200);
  ok(etatDe() === false && (await visibles(page))[2], "règle coupée : « Nouveautés » revient (sans recharger la page)");
  ok(await page.evaluer(`window.__marqueEssai === 1`), "la page n'a pas été rechargée (marque posée avant, toujours là)");
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapAnnuler" })); true`);
  await pause(1200);
  ok(etatDe() === true && !(await visibles(page))[2], "« Annuler la dernière » rallume la règle coupée");
  const paquet = () => lireJson("zap.json").filter((r) => r.paquet === "anime-sama-sans-pub").map((r) => r.actif).join();
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapPaquet", id: "anime-sama-sans-pub", actif: true })); true`);
  await pause(800);
  ok(paquet() === "true,true,true,true", "préréglage allumé");
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapPaquet", id: "anime-sama-sans-pub", actif: false })); true`);
  await pause(800);
  ok(paquet() === "false,false,false,false", "préréglage coupé");
  await panneau.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapAnnuler" })); true`);
  await pause(800);
  ok(paquet() === "true,true,true,true", "« Annuler la dernière » le rallume comme avant");
  ok(/annulation \(Préréglage remis comme avant/.test(journal()), "et le dit");

  page.fermer();
  panneau.fermer();
  barre.fermer();
} catch (e) {
  ok(false, e.message);
}
const erreurs = journal().split("\n").filter((l) => /erreur d'interface|page :.*Error/.test(l));
ok(erreurs.length === 0, `aucune erreur d'interface au journal${erreurs.length ? ` : ${erreurs[0]}` : ""}`);

try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  /* deja parti */
}
serveur.close();
await pause(2500);
try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
