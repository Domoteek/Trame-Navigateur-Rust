#!/usr/bin/env node
/**
 * Banc d'essai, sur le vrai binaire en Trame caché : mode sans échec et sauvegarde des
 * extensions Chrome (demande de Clément du 2026-12-08, « tout, de 1 à 7 »).
 *
 * Une extension d'essai, avec une clé (son identifiant est donc stable, comme une extension du
 * magasin), garde un secret dans `chrome.storage.local` et l'affiche dans la page.
 *
 *   1. profil A : l'extension écrit son secret ; sauvegarde avec ses réglages, chiffrés ;
 *      le fichier ne contient le secret nulle part en clair ;
 *   2. deux démarrages interrompus (tués) → le 3e est en mode sans échec : extension non
 *      chargée, Réglages ouverts sur les extensions ; on la désactive ; au démarrage normal
 *      suivant elle ne revient pas ;
 *   3. profil B, vierge (l'extension y est posée, sans secret) : restauration avec un faux mot
 *      de passe → refusée, Trame reste ouvert ; avec le bon → Trame se ferme, et au démarrage
 *      suivant l'extension retrouve son secret.
 *
 * Usage : node outils/eprouver-sans-echec-sauvegarde.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19498);
const BINAIRE = process.env.TRAME_BINAIRE || path.join(process.cwd(), "target", "release", "trame.exe");
const SECRET = "valeur-secrete-42";
const MDP = "mot de passe solide";

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

// ---- l'extension d'essai, avec sa clé (identifiant = empreinte de la clé, comme Chrome)
const { publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
const der = publicKey.export({ type: "spki", format: "der" });
const ID = [...createHash("sha256").update(der).digest().subarray(0, 16).toString("hex")]
  .map((c) => String.fromCharCode(97 + parseInt(c, 16)))
  .join("");
function poserExtension(profil) {
  const d = path.join(profil, "extensions-chrome", ID);
  fs.mkdirSync(d, { recursive: true });
  fs.writeFileSync(path.join(d, "manifest.json"), JSON.stringify({
    manifest_version: 3,
    name: "Essai sauvegarde",
    version: "1.0",
    key: der.toString("base64"),
    permissions: ["storage"],
    content_scripts: [{ matches: ["http://127.0.0.1/*"], js: ["c.js"], run_at: "document_idle" }],
  }));
  fs.writeFileSync(path.join(d, "c.js"), `
    chrome.storage.local.get("secret").then((r) => {
      if (!r.secret && location.search.includes("ecrire")) {
        chrome.storage.local.set({ secret: ${JSON.stringify(SECRET)} });
        document.documentElement.dataset.secret = "ecrit";
      } else {
        document.documentElement.dataset.secret = r.secret || "aucun";
      }
    });`);
}

// ---- une page locale (rien ne sort de la machine)
const serveur = http.createServer((_, r) => { r.writeHead(200, { "content-type": "text/html" }); r.end("<title>essai</title><p>essai</p>"); });
await new Promise((ok) => serveur.listen(0, "127.0.0.1", ok));
const PAGE = `http://127.0.0.1:${serveur.address().port}/`;

let enfant = null;
function lancer(profil, adresse, env = {}) {
  enfant = spawn(BINAIRE, [adresse], {
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, ...env },
    stdio: "ignore",
  });
  return enfant;
}
async function tuer() {
  if (!enfant) return;
  try { execFileSync("taskkill", ["/F", "/T", "/PID", String(enfant.pid)], { stdio: "ignore" }); } catch { /* parti */ }
  enfant = null;
  await pause(2500);
}
async function sorti(e, delai = 20000) {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    try { process.kill(e.pid, 0); } catch { return true; }
    await pause(250);
  }
  return false;
}
/** Ce que l'extension a écrit dans la page (recharge jusqu'à ce que le script soit passé). */
async function secretDeLaPage(attendu, delai = 30000) {
  const cible = await attendreCible(PORT, PAGE, 45000);
  const cdp = await connecter(cible.webSocketDebuggerUrl);
  const fin = Date.now() + delai;
  let vu = "";
  while (Date.now() < fin) {
    vu = (await cdp.evaluer("document.documentElement.dataset.secret || ''").catch(() => "")) || "";
    if (vu && (!attendu || vu === attendu)) break;
    await cdp.envoyer("Page.reload").catch(() => {});
    await pause(1500);
  }
  cdp.fermer();
  return vu;
}
async function barre() {
  const b = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  return {
    envoyer: (m) => b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(m))}), true`),
    fermer: () => b.fermer(),
  };
}
const journal = (profil) => { try { return fs.readFileSync(path.join(profil, "trame.log"), "utf8"); } catch { return ""; } };

const A = fs.mkdtempSync(path.join(os.tmpdir(), "trame-se-a-"));
const B = fs.mkdtempSync(path.join(os.tmpdir(), "trame-se-b-"));
const fichier = path.join(os.tmpdir(), `trame-se-${process.pid}.trame`);
for (const p of [A, B]) fs.writeFileSync(path.join(p, "reglages.json"), JSON.stringify({ astuces: false }));
poserExtension(A);

try {
  console.log(`extension d'essai : ${ID}`);
  console.log("\n1. profil A : le secret, puis la sauvegarde chiffrée");
  lancer(A, PAGE + "?ecrire");
  let vu = await secretDeLaPage("");
  ok(vu === "ecrit" || vu === SECRET, `l'extension tourne et écrit son secret (${vu})`);
  await pause(1500);
  ok((await secretDeLaPage(SECRET)) === SECRET, "le secret est relu après rechargement");
  const b = await barre();
  await b.envoyer({ m: "sauvegardeEnregistrer", contenus: ["favoris", "extensions-chrome", "reglages-extensions"], motDePasse: MDP, chemin: fichier });
  for (let i = 0; i < 40 && !fs.existsSync(fichier); i++) await pause(250);
  await pause(800);
  b.fermer();
  const texte = fs.existsSync(fichier) ? fs.readFileSync(fichier, "utf8") : "";
  const archive = texte ? JSON.parse(texte) : {};
  ok(archive.donnees?.["reglages-extensions"]?.extensions?.[0]?.id === ID, "les réglages de l'extension sont dans la sauvegarde");
  ok(archive.donnees?.["extensions-chrome"]?.some((e) => e.id === ID), "la liste des extensions aussi");
  ok(!texte.includes(SECRET) && !texte.includes(Buffer.from(SECRET).toString("base64").slice(0, 16)), "le secret n'y est nulle part en clair");
  await tuer();

  console.log("\n2. deux démarrages interrompus → mode sans échec");
  const sonde = { TRAME_SONDE_SANS_ECHEC: "1" };
  for (let i = 0; i < 2; i++) {
    lancer(A, PAGE, sonde);
    await attendreCible(PORT, PAGE, 45000);
    await tuer();
  }
  lancer(A, PAGE, sonde);
  await attendreCible(PORT, PAGE, 45000);
  await pause(6000);
  ok(/mode sans echec : 2 démarrages interrompus/.test(journal(A)), "le journal le dit");
  vu = await secretDeLaPage("", 6000);
  ok(vu === "", `extension pas chargée en mode sans échec (${vu || "rien"})`);
  ok((await cibles(PORT)).some((t) => t.url.includes("reglages.html#extensions")), "les Réglages s'ouvrent sur les extensions");
  const b2 = await barre();
  await b2.envoyer({ m: "chromeDesactiver", id: ID });
  await pause(1500);
  b2.fermer();
  ok(fs.existsSync(path.join(A, "extensions-chrome-desactivees", ID)), "désactivée en mode sans échec (dossier mis de côté)");
  await tuer();
  fs.writeFileSync(path.join(A, "demarrages.json"), JSON.stringify({ interrompus: 0 }));
  lancer(A, PAGE);
  await attendreCible(PORT, PAGE, 45000);
  await pause(5000);
  ok(!/mode sans echec/.test(journal(A).split("Trame demarre").pop()), "démarrage normal");
  vu = await secretDeLaPage("", 6000);
  ok(vu === "", `au démarrage normal, l'extension désactivée ne revient pas (${vu || "rien"})`);
  await tuer();

  console.log("\n3. profil B : restauration à la carte");
  poserExtension(B);
  lancer(B, PAGE);
  ok((await secretDeLaPage("aucun")) === "aucun", "profil B : l'extension n'a pas de secret");
  const b3 = await barre();
  await b3.envoyer({ m: "sauvegardeRestaurer", chemin: fichier });
  await pause(2500);
  await b3.envoyer({ m: "sauvegardeRestaurerConfirmer", contenus: ["reglages-extensions"], extensions: [ID], motDePasse: "faux mot de passe" });
  await pause(4000);
  ok(/reglages des extensions refuses \(mot de passe incorrect/.test(journal(B)), "faux mot de passe : refusé");
  const resteOuvert = !(await sorti(enfant, 1500));
  ok(resteOuvert, "Trame reste ouvert, rien n'est appliqué");
  const e = enfant;
  await b3.envoyer({ m: "sauvegardeRestaurerConfirmer", contenus: ["reglages-extensions"], extensions: [ID], motDePasse: MDP });
  b3.fermer();
  ok(await sorti(e, 30000), "bon mot de passe : Trame se ferme pour appliquer");
  enfant = null;
  await pause(2000);
  lancer(B, PAGE);
  vu = await secretDeLaPage(SECRET, 30000);
  ok(vu === SECRET, `au démarrage suivant, l'extension retrouve son secret (${vu})`);
  ok(/restauration : restauré : Réglages des extensions Chrome \(1\)/.test(journal(B)), "le journal dit ce qui a été restauré");
  ok(fs.readdirSync(B).some((n) => n.startsWith("avant-restauration-")), "l'ancien stockage est gardé");
  await tuer();

  // 4. (réseau : `--magasin`) une extension du magasin absente est réinstallée après restauration,
  // la fautive décochée ne l'est pas. Le fichier est retouché à la main : il doit être signalé.
  if (process.argv.includes("--magasin")) {
    console.log("\n4. réinstallation depuis le magasin, fichier retouché signalé");
    const DARK = "eimadpbcbfnmbkopoojfekhnkhdbieeh"; // Dark Reader
    const FAUTIVE = "cjpalhdlnbpafiamejdnhcphjbkeiagm"; // uBlock Origin, décochée
    const C = fs.mkdtempSync(path.join(os.tmpdir(), "trame-se-c-"));
    fs.writeFileSync(path.join(C, "reglages.json"), JSON.stringify({ astuces: false }));
    const retouche = JSON.parse(fs.readFileSync(fichier, "utf8"));
    retouche.donnees["extensions-chrome"] = [
      { id: DARK, nom: "Dark Reader", source: "magasin", actif: true },
      { id: FAUTIVE, nom: "Fautive", source: "magasin", actif: true },
    ];
    fs.writeFileSync(fichier, JSON.stringify(retouche));
    lancer(C, PAGE);
    await attendreCible(PORT, PAGE, 45000);
    const b4 = await barre();
    await b4.envoyer({ m: "sauvegardeRestaurer", chemin: fichier });
    await pause(2500);
    ok(/l'empreinte ne correspond pas/.test(journal(C)), "fichier retouché repéré");
    const e4 = enfant;
    await b4.envoyer({ m: "sauvegardeRestaurerConfirmer", contenus: ["extensions-chrome"], extensions: [DARK] });
    b4.fermer();
    ok(await sorti(e4, 30000), "Trame se ferme pour appliquer");
    enfant = null;
    await pause(2000);
    lancer(C, PAGE);
    let installee = false;
    for (let i = 0; i < 120 && !installee; i++) {
      installee = fs.existsSync(path.join(C, "extensions-chrome", DARK, "manifest.json"));
      await pause(500);
    }
    ok(installee, "Dark Reader réinstallée depuis le magasin");
    ok(!fs.existsSync(path.join(C, "extensions-chrome", FAUTIVE)), "la fautive, décochée, ne revient pas");
    await tuer();
    try { fs.rmSync(C, { recursive: true, force: true }); } catch { /* moteur */ }
  }
} catch (e) {
  console.log(`  ECHEC ${e.message}`);
  echecs += 1;
  await tuer();
} finally {
  serveur.close();
  for (const p of [A, B]) { try { fs.rmSync(p, { recursive: true, force: true }); } catch { /* moteur */ } }
  try { fs.rmSync(fichier, { force: true }); } catch { /* */ }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout passe");
process.exit(echecs ? 1 : 0);
