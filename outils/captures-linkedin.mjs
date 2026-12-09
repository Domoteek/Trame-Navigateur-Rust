#!/usr/bin/env node
/**
 * Captures de Trame pour une présentation (post LinkedIn, 2026-12-09), sur un profil de
 * démonstration jetable : aucun site ni réglage de Clément. Trame caché (ne vole pas le focus) ;
 * chaque surface (rail, barre, page, volet) est capturée par CDP puis recomposée en une image de
 * fenêtre par `docs/linkedin/assembler.mjs`.
 *
 * Usage : node outils/captures-linkedin.mjs [dossier]   (défaut : docs/linkedin/captures)
 */
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19501);
const BINAIRE = process.env.TRAME_BINAIRE || path.join(process.cwd(), "target", "release", "trame.exe");
const SORTIE = path.resolve(process.argv[2] || "docs/linkedin/captures");
fs.mkdirSync(SORTIE, { recursive: true });

// ---- profil de démonstration
const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-demo-"));
// Passages uniques déjà faits : pas de message de premier démarrage sur les captures.
fs.writeFileSync(path.join(profil, "reglages.json"), JSON.stringify({
  astuces: false, barre_extensions: false, pub_youtube_revue: true, pistage_revu: true, zap_noms_revus: true,
}));
const fils = [
  { nom: "Week-end à Lisbonne", onglets: [
    ["https://fr.wikipedia.org/wiki/Lisbonne", "Lisbonne — Wikipédia"],
    ["https://fr.wikipedia.org/wiki/Tramway_de_Lisbonne", "Tramway de Lisbonne — Wikipédia"],
    ["https://fr.wikipedia.org/wiki/Alfama", "Alfama — Wikipédia"],
    ["https://fr.wikipedia.org/wiki/Pastel_de_nata", "Pastel de nata — Wikipédia"],
  ] },
  { nom: "Apprendre Rust", onglets: [
    ["https://www.rust-lang.org/fr", "Rust"],
    ["https://doc.rust-lang.org/book/", "The Rust Programming Language"],
    ["https://github.com/tauri-apps/wry", "tauri-apps/wry"],
  ] },
  { nom: "Idées cadeaux", onglets: [
    ["https://fr.wikipedia.org/wiki/Jeu_de_soci%C3%A9t%C3%A9", "Jeu de société — Wikipédia"],
    ["https://fr.wikipedia.org/wiki/Puzzle", "Puzzle — Wikipédia"],
  ] },
];
const maintenant = Date.now();
let id = 1;
const session = { onglets: [], fils: [], actif: 1, rail_replie: false, prochain_onglet: 1, prochain_fil: 1 };
fils.forEach((f, i) => {
  session.fils.push({ id: i + 1, nom: f.nom, auto_nom: false, cree_le: maintenant, actif_le: maintenant - i * 60000, replie: false });
  for (const [url, titre] of f.onglets) {
    session.onglets.push({ id, url, titre, fil: i + 1, parent: null, declencheur: "saisie", cree_le: maintenant, dernier_focus: maintenant - id * 1000, nb_focus: 3, temps_actif_ms: 60000, defilement: 0, ancre: false, a_lire: false, vitalite: 0.9 });
    id += 1;
  }
});
session.prochain_onglet = id;
session.prochain_fil = fils.length + 1;
fs.writeFileSync(path.join(profil, "session.json"), JSON.stringify(session, null, 2));

const enfant = spawn(BINAIRE, [], {
  env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", TRAME_TAILLE: "1440x900", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
  stdio: "ignore",
});

/** Capture d'une cible CDP : image + taille CSS. */
async function capturer(cible) {
  const c = await connecter(cible.webSocketDebuggerUrl);
  const taille = await c.evaluer("({ l: innerWidth, h: innerHeight, dpr: devicePixelRatio, x: screenX, y: screenY })");
  const { data } = await c.envoyer("Page.captureScreenshot", { format: "png" });
  c.fermer();
  return { ...taille, png: Buffer.from(data, "base64") };
}
const surface = async (nom) => (await cibles(PORT)).find((t) => t.type === "page" && t.url.includes(`surface=${nom}`));
const visibles = async () => {
  const pages = (await cibles(PORT)).filter((t) => t.type === "page" && !t.url.includes("surface=") && !t.url.startsWith("devtools"));
  const out = [];
  for (const t of pages) {
    try {
      const c = await connecter(t.webSocketDebuggerUrl);
      const v = await c.evaluer("document.visibilityState === 'visible'");
      c.fermer();
      if (v) out.push(t);
    } catch { /* cible partie */ }
  }
  return out;
};

/** Une « fenêtre » : rail, barre, pages visibles (et le volet s'il est ouvert). */
async function vue(nom, avecVolet = false) {
  await pause(800);
  const parts = { rail: await capturer(await surface("rail")), barre: await capturer(await surface("barre")), pages: [] };
  for (const t of await visibles()) {
    const url = t.url;
    if (url.includes("zap.html")) {
      if (avecVolet) parts.volet = await capturer(t);
      continue;
    }
    parts.pages.push({ url, ...(await capturer(t)) });
  }
  parts.pages.sort((a, b) => a.x - b.x);
  const dossier = path.join(SORTIE, nom);
  fs.mkdirSync(dossier, { recursive: true });
  const description = { rail: null, barre: null, pages: [], volet: null };
  for (const [cle, v] of Object.entries(parts)) {
    if (!v) continue;
    if (Array.isArray(v)) {
      v.forEach((p, i) => {
        fs.writeFileSync(path.join(dossier, `page-${i}.png`), p.png);
        description.pages.push({ fichier: `page-${i}.png`, l: p.l, h: p.h, x: p.x, y: p.y, url: p.url });
      });
    } else {
      fs.writeFileSync(path.join(dossier, `${cle}.png`), v.png);
      description[cle] = { fichier: `${cle}.png`, l: v.l, h: v.h, x: v.x, y: v.y };
    }
  }
  fs.writeFileSync(path.join(dossier, "vue.json"), JSON.stringify(description, null, 2));
  console.log(`  ${nom} : rail ${description.rail?.l}×${description.rail?.h}, barre ${description.barre?.l}×${description.barre?.h}, ${description.pages.length} page(s)${description.volet ? ", volet" : ""}`);
}

try {
  const page = await connecter((await attendreCible(PORT, "wiki/Lisbonne", 60000)).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 30000 });
  await pause(9000); // les messages de démarrage s'effacent
  page.fermer();
  const barre = await connecter((await surface("barre")).webSocketDebuggerUrl);
  const ipc = (m) => barre.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(m))}), true`);

  console.log("1. vue d'ensemble");
  await vue("1-ensemble");

  console.log("2. côte à côte");
  await ipc({ m: "coteAvec", id: 2, cote: "droite" });
  await attendreCible(PORT, "Tramway_de_Lisbonne", 30000);
  await pause(5000);
  await vue("2-cote-a-cote");
  await ipc({ m: "coteFermer" });
  await pause(1500);

  console.log("3. masquer des éléments");
  // Une vraie règle de démonstration : la colonne « Apparence » de Wikipédia, choisie depuis la
  // page comme le ferait le clic (vignette comprise).
  const pg = await connecter((await attendreCible(PORT, "wiki/Lisbonne")).webSocketDebuggerUrl);
  await pg.evaluer(`(()=>{const el=document.querySelector(".vector-column-end");const b=el.getBoundingClientRect();
    window.ipc.postMessage(JSON.stringify({m:"zapChoisi",selecteur:".vector-column-end",libelle:"Colonne « Apparence »",texte:"",titre:"",action:"",valeur:"",zone:{x:b.left+scrollX,y:b.top+scrollY,l:b.width,h:Math.min(b.height,600)}}));return true})()`);
  pg.fermer();
  await pause(2500);
  await ipc({ m: "zap" });
  await pause(2500);
  // Pour la photo seulement : la ligne des préréglages d'autres sites (pubs YouTube) n'est pas le sujet.
  const volet = await connecter((await attendreCible(PORT, "zap.html")).webSocketDebuggerUrl);
  await volet.evaluer(`[...document.querySelectorAll(".section")].forEach(s=>{if(/PR[ÉE]R[ÉE]GLAGES|Préréglages/i.test(s.textContent.slice(0,60)))s.style.display="none"}),true`);
  volet.fermer();
  await vue("3-masquer", true);
  await ipc({ m: "zap" });
  await pause(1000);

  console.log("4. réglages : sauvegarde");
  await ipc({ m: "ouvrirReglages", rubrique: "donnees" });
  const reg = await connecter((await attendreCible(PORT, "reglages.html", 20000)).webSocketDebuggerUrl);
  await pause(2500);
  // Le chemin du profil contient le nom de la session Windows : jamais sur une image publique.
  const anonymiser = () => reg.evaluer(`(()=>{const w=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT);let n;while((n=w.nextNode()))if(/AppData|\\\\Users\\\\/i.test(n.nodeValue))n.nodeValue="%LOCALAPPDATA%\\\\Trame";return true})()`);
  await anonymiser();
  await vue("4-sauvegarde");

  console.log("5. réglages : dépannage");
  await reg.evaluer(`(document.querySelector('[data-rubrique="general"]').click(), true)`);
  await pause(600);
  // « Rapport pour Claude » est un outil maison : pas sur une image publique (choix de Clément).
  await reg.evaluer(`(document.getElementById("btn-rapport").closest(".ligne").style.display = "none", true)`);
  await reg.evaluer(`(document.getElementById("btn-sans-echec").scrollIntoView({ block: "center" }), true)`);
  await pause(800);
  await anonymiser();
  await vue("5-depannage");
  reg.fermer();
  barre.fermer();
} catch (e) {
  console.log(`ECHEC ${e.message}`);
  process.exitCode = 1;
} finally {
  try { execFileSync("taskkill", ["/F", "/T", "/PID", String(enfant.pid)], { stdio: "ignore" }); } catch { /* parti */ }
  await pause(1500);
  try { fs.rmSync(profil, { recursive: true, force: true }); } catch { /* moteur */ }
}
