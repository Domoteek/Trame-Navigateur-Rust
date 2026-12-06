#!/usr/bin/env node
/**
 * Banc d'essai des extensions MAISON (dossier `extensions/`, moteur décrit dans
 * docs/FORMAT-EXTENSION.md), sur le vrai binaire : Trame caché, profil jetable, port à part.
 *
 * Vérifie :
 *   - Compteur de visites : rien à la 1re visite, « 2ᵉ visite ici » à la 2e, compte par site ;
 *   - Temps de lecture   : pastille sur un long texte, rien sur un texte court, la croix la
 *                          masque pour CE site (stockage cloisonné par site depuis 0.4.112) ;
 *   - Nuit douce         : la feuille s'injecte quand on l'allume (le détail de son rendu est
 *                          éprouvé par eprouver-nuit-douce.mjs) ;
 *   - Saute-pub          : s'injecte sur youtube.com quand on l'allume (réseau ; --sans-reseau) ;
 *   - le gabarit de l'aide (« Créer une extension ») : `await` au premier niveau du script,
 *     stockage, CSS — exactement ce que la notice apprend à écrire.
 *
 * Usage : node outils/eprouver-extensions-maison.mjs [--sans-reseau]
 *         (TRAME_BINAIRE=… pour un autre binaire, TRAME_PORT_ESSAI=… pour un autre port)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause, raccourciClavier } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19491);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const SANS_RESEAU = process.argv.includes("--sans-reseau");
const profil = mkdtempSync(join(tmpdir(), "trame-ext-maison-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

// ---- profil : Nuit douce et Saute-pub allumés (livrés éteints), gabarit de la notice posé.
writeFileSync(
  join(profil, "reglages.json"),
  JSON.stringify({ extensions_etat: { "nuit-douce": true, "saute-pub": true }, pub_youtube_revue: true, pistage_revu: true }),
);
// Registre vide = profil neuf, qui reçoit toutes les livrées. Sans lui, le dossier du gabarit
// posé d'avance ferait croire à un ancien profil (profile.rs, amorcer_extensions).
writeFileSync(join(profil, "extensions-livrees.json"), "[]");
const gabarit = join(profil, "extensions", "mon-extension");
mkdirSync(gabarit, { recursive: true });
// Le gabarit tel que la notice le donne (ui/notice.js, fiche « Créer une extension »).
writeFileSync(
  join(gabarit, "manifest.json"),
  JSON.stringify({
    name: "Mon extension",
    version: "0.1.0",
    description: "Essai du gabarit de la notice.",
    matches: ["*://*/*"],
    js: ["contenu.js"],
    css: ["style.css"],
  }),
);
writeFileSync(
  join(gabarit, "contenu.js"),
  `const { vues = 0 } = await chrome.storage.local.get({ vues: 0 });
await chrome.storage.local.set({ vues: vues + 1 });
const badge = document.createElement("div");
badge.className = "mon-badge";
badge.textContent = "Vue " + (vues + 1) + " fois";
document.body.appendChild(badge);
`,
);
writeFileSync(join(gabarit, "style.css"), `.mon-badge { position: fixed; left: 12px; bottom: 12px; }`);

// ---- pages locales
const LONG = Array.from({ length: 60 }, (_, i) => `<p>Paragraphe ${i} : un texte assez long pour mériter une estimation de lecture, avec des mots en nombre suffisant.</p>`).join("");
const PAGES = {
  article: `<!doctype html><html><head><title>article</title></head><body style="background:#fff;color:#222"><article><h1>Un long article</h1>${LONG}</article></body></html>`,
  court: `<!doctype html><title>court</title><body><p>Trois mots seulement.</p></body>`,
};
const serveur = http.createServer((req, res) => {
  const nom = new URL(req.url, "http://x").pathname.slice(1);
  res.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
  res.end(PAGES[nom] || "<!doctype html><title>vide</title>");
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const PORT = serveur.address().port;
const ICI = `http://127.0.0.1:${PORT}`;
const AUTRE = `http://localhost:${PORT}`; // autre site pour le cloisonnement

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP}`,
  },
  stdio: "ignore",
});
const tuer = () => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};

let barre;
async function aller(url) {
  await barre.evaluer(`(() => {
    const c = document.getElementById("couture");
    c.focus();
    c.value = ${JSON.stringify(url)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: false, bubbles: true, cancelable: true }));
  })()`);
}

// État vu dans la page. `__trame_ext` est posé AVANT le corps du script : un script qui ne
// s'analyse pas (SyntaxError) ne le pose pas.
const MESURE = `(() => ({
  injectees: Object.keys(window.__trame_ext || {}).sort(),
  compteur: (document.getElementById("trame-compteur-visites") || {}).textContent || null,
  lecture: (document.getElementById("trame-temps-lecture") || {}).textContent || null,
  nuit: [...document.querySelectorAll('style[data-trame-ext="nuit-douce"]')].length > 0,
  gabarit: (document.querySelector(".mon-badge") || {}).textContent || null,
  // La position (pas la couleur : Nuit douce, allumée ici, repeint le texte).
  gabaritCss: document.querySelector(".mon-badge") ? getComputedStyle(document.querySelector(".mon-badge")).position : null,
  sautePub: !!window.__trameSautePub,
  amorce: typeof window.__trame_make,
  url: location.href,
}))()`;

async function page(fin) {
  let cible;
  for (let i = 0; i < 20 && !cible; i++) {
    cible = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes(fin));
    if (!cible) await pause(500);
  }
  if (!cible) throw new Error(`page introuvable : ${fin} (${(await cibles(PORT_CDP)).map((t) => t.url).join(" | ")})`);
  const p = await connecter(cible.webSocketDebuggerUrl);
  await p.envoyer("Runtime.enable");
  return p;
}
async function mesurer(url, fin, attente = 3000) {
  await aller(url);
  await pause(attente);
  const p = await page(fin);
  const m = await p.evaluer(MESURE);
  p.fermer();
  return m;
}

try {
  barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(3000);

  console.log("\n1re visite de l'article");
  let m = await mesurer(`${ICI}/article`, "/article");
  console.log("  ", JSON.stringify(m));
  for (const id of ["compteur-visites", "temps-lecture", "nuit-douce", "mon-extension"]) {
    ok(m.injectees.includes(id), `${id} injectée`);
  }
  ok(!m.injectees.includes("saute-pub"), "saute-pub ne s'applique pas hors de YouTube");
  ok(m.compteur === null, "Compteur : rien à la 1re visite");
  ok(/min · .* mots/.test(m.lecture || ""), `Temps de lecture : pastille (${m.lecture})`);
  ok(m.nuit, "Nuit douce : feuille injectée");
  ok(m.gabarit === "Vue 1 fois", `gabarit de la notice : await au premier niveau + stockage (${m.gabarit})`);
  ok(m.gabaritCss === "fixed", "gabarit de la notice : style.css appliqué");

  console.log("\n2e visite, puis croix du Temps de lecture");
  m = await mesurer(`${ICI}/article?2`, "/article?2");
  console.log("  ", JSON.stringify(m));
  ok(/^2ᵉ visite ici$/.test(m.compteur || ""), `Compteur : « ${m.compteur} »`);
  ok(m.gabarit === "Vue 2 fois", `gabarit : le stockage survit d'une page à l'autre (${m.gabarit})`);
  let p = await page("/article?2");
  await p.evaluer(`document.querySelector("#trame-temps-lecture button").click()`);
  await p.evaluer(`document.getElementById("trame-compteur-visites").click()`);
  await pause(1200);
  const apres = await p.evaluer(`({ lecture: !!document.getElementById("trame-temps-lecture"), compteur: !!document.getElementById("trame-compteur-visites") })`);
  p.fermer();
  ok(!apres.lecture, "la croix retire la pastille");
  ok(!apres.compteur, "un clic ferme la bulle du Compteur");

  console.log("\n3e visite (même site), puis autre site");
  m = await mesurer(`${ICI}/article?3`, "/article?3");
  ok(m.lecture === null, "pastille masquée pour ce site");
  ok(m.compteur === "3ᵉ visite ici", `Compteur : « ${m.compteur} »`);
  m = await mesurer(`${AUTRE}/article`, `localhost:${PORT}/article`);
  console.log("  ", JSON.stringify(m));
  ok(m.lecture !== null, "autre site : la pastille revient (choix retenu par site)");
  ok(m.compteur === null, "autre site : son propre compte (1re visite)");

  m = await mesurer(`${ICI}/court`, "/court");
  ok(m.lecture === null, "texte court : pas de pastille");

  // ---- L'aide pour créer la sienne : Réglages → Extensions → Trame.
  console.log("\nRéglages → « Créer une extension », puis « Guide »");
  p = await page("/court");
  await raccourciClavier(p, "reglages");
  p.fermer();
  await pause(2500);
  const reg = await page("reglages");
  // TRAME_CAPTURE=<dossier> : captures des Réglages et de la fiche (contrôle à l'œil). Seule la
  // page affichée se capture : les Réglages avant que l'exemple ne passe devant.
  const capturer = async (cdp, nom) => {
    if (!process.env.TRAME_CAPTURE) return;
    try {
      const { data } = await cdp.envoyer("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(process.env.TRAME_CAPTURE, nom), Buffer.from(data, "base64"));
    } catch (e) {
      console.log(`   (capture ${nom} impossible : ${e.message})`);
    }
  };
  if (process.env.TRAME_CAPTURE) {
    await reg.evaluer(`(document.querySelector('[data-rubrique="extensions"]').click(), document.querySelector('[data-liste="trame"]').click(), document.getElementById("btn-creer-ext").scrollIntoView({ block: "center" }), true)`);
    await pause(800);
    await capturer(reg, "reglages-extensions.png");
  }
  await reg.evaluer(`document.getElementById("btn-creer-ext").click()`);
  await pause(4000);
  // `mon-extension` existe déjà (le gabarit ci-dessus) : la nouvelle doit être `-2`, sans
  // toucher à la première.
  const cree = existsSync(join(profil, "extensions", "mon-extension-2", "manifest.json"));
  ok(cree, "le bouton pose mon-extension-2 dans le profil");
  ok(readFileSync(join(gabarit, "contenu.js"), "utf8").startsWith("const { vues"), "la première n'est pas écrasée");
  const exemple = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes("example.com"));
  ok(!!exemple, "la page d'exemple s'ouvre");
  if (exemple && !SANS_RESEAU) {
    await pause(3000);
    const ex = await connecter(exemple.webSocketDebuggerUrl);
    await ex.envoyer("Runtime.enable");
    const bulle = await ex.evaluer(`(document.querySelector(".mon-extension-bulle") || {}).textContent || null`);
    ex.fermer();
    ok(/Mon extension marche ! Visite n° 1 ici\./.test(bulle || ""), `le modèle marche sur example.com (« ${bulle} »)`);
  }
  await reg.evaluer(`document.getElementById("btn-guide-ext").click()`);
  reg.fermer();
  await pause(3500);
  if (!(await cibles(PORT_CDP)).some((t) => t.url.includes("aide.html"))) {
    console.log("   cibles :", (await cibles(PORT_CDP)).map((t) => t.url).join(" | "));
  }
  const aide = await page("aide.html");
  await capturer(aide, "notice-creer-extension.png");
  await aide.evaluer(`document.querySelector(".fiche .codes").scrollIntoView()`);
  await capturer(aide, "notice-creer-extension-code.png");
  const fiche = await aide.evaluer(`({
    hash: location.hash,
    titre: (document.querySelector(".fiche h2") || {}).textContent,
    codes: [...document.querySelectorAll(".fiche .code pre")].map((n) => n.textContent),
    boutons: [...document.querySelectorAll(".fiche .actions button")].map((b) => b.textContent),
    injectees: Object.keys(window.__trame_ext || {}),
  })`);
  aide.fermer();
  console.log("  ", JSON.stringify({ ...fiche, codes: fiche.codes.length }));
  ok(fiche.hash === "#creer-extension" && fiche.titre === "Créer ton extension", "« Guide » ouvre la fiche de la Notice");
  ok(fiche.codes.length === 4, "4 blocs de code (manifeste, script, style, recettes)");
  let manifesteNotice = null;
  try { manifesteNotice = JSON.parse(fiche.codes[0]); } catch {}
  ok(manifesteNotice && manifesteNotice.name && Array.isArray(manifesteNotice.matches), "le manifeste de la Notice est du JSON valide");
  ok(fiche.boutons.includes("Créer une extension"), "la fiche propose « Créer une extension »");
  ok(fiche.injectees.length === 0, `aucune extension dans les pages internes de Trame (${fiche.injectees.join(", ")})`);

  if (!SANS_RESEAU) {
    console.log("\nYouTube");
    m = await mesurer("https://www.youtube.com/", "youtube.com", 9000);
    console.log("  ", JSON.stringify(m));
    ok(m.injectees.includes("saute-pub") && m.sautePub, "saute-pub injecté et lancé sur YouTube");
  }
} catch (e) {
  console.error("ERREUR", e);
  echecs += 1;
} finally {
  try { barre && barre.fermer(); } catch {}
  tuer();
  serveur.close();
  await pause(1500);
  if (process.env.TRAME_GARDER) console.log("profil gardé :", profil);
  else try { rmSync(profil, { recursive: true, force: true }); } catch {}
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
