#!/usr/bin/env node
/**
 * Banc d'essai de l'ONGLET ACTIF vu par la fenêtre d'une extension (`ui/onglet-extension.js`), sur
 * le vrai binaire, en fenêtre cachée (ne vole pas le focus), sans réseau, avec des cookies factices.
 *
 * Demande de Clément (2026-12-23) : « Get cookies.txt LOCALLY » n'affichait aucun cookie et
 * exportait un fichier vide. WebView2 répondait à `chrome.tabs.query({active, currentWindow})` par
 * la fenêtre de l'extension elle-même.
 *
 * Trois extensions d'essai font les mêmes appels que la vraie, avec des permissions différentes :
 * une complète, une sans `cookies`, une sans `host_permissions`. La vraie est éprouvée aussi quand
 * elle est installée sur le poste (seul son code est copié, jamais ses données).
 *
 * Vérifie aussi que le panneau de droite n'obéit qu'aux pages de Trame : une extension d'essai y
 * ouvrait un onglet par `window.ipc.postMessage` (mesuré le 2026-12-23).
 *
 * Usage : node outils/eprouver-cookies-extension.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync } from "node:crypto";
import { createServer } from "node:http";
import { mkdtempSync, mkdirSync, cpSync, writeFileSync, existsSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19531);
const PORT_HTTP = PORT_CDP + 2;
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const VRAIE = "cclelndahbckbenkjhflpdbgdldlbecc";
const SOURCE_VRAIE = join(process.env.LOCALAPPDATA || "", "Trame", "extensions-chrome", VRAIE);
const profil = mkdtempSync(join(tmpdir(), "trame-cookies-ext-"));
// Un nom de site propre à ce lancement : le fichier exporté porte ce nom, et le moteur l'écrit dans le
// vrai dossier « Téléchargements » de Windows (effacé ensuite), où il ne doit heurter aucun autre.
const HOTE = `un-${process.pid}.localhost`;
const UN = `http://${HOTE}:${PORT_HTTP}/page?a=1#bas`;
const DEUX = `http://deux.localhost:${PORT_HTTP}/`;
const SECRET = `http://prive.localhost:${PORT_HTTP}/`;

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

/** Écrit une extension d'essai et rend son identifiant (l'empreinte de sa clé, comme Chromium). */
function extension(nom, droits) {
  const cle = generateKeyPairSync("rsa", { modulusLength: 2048 }).publicKey.export({ type: "spki", format: "der" });
  const id = [...createHash("sha256").update(cle).digest("hex").slice(0, 32)]
    .map((c) => String.fromCharCode(97 + parseInt(c, 16))).join("");
  const d = join(profil, "extensions-chrome", id);
  mkdirSync(d, { recursive: true });
  writeFileSync(join(d, "manifest.json"), JSON.stringify({
    manifest_version: 3, name: `essai ${nom}`, version: "1.0", key: cle.toString("base64"),
    action: { default_popup: "popup.html" }, ...droits,
  }));
  writeFileSync(join(d, "popup.html"), `<!doctype html><body style="width:300px;height:200px">${nom}</body>`);
  return id;
}
const COMPLETE = extension("complete", { permissions: ["cookies", "tabs"], host_permissions: ["<all_urls>"] });
const SANS_COOKIES = extension("sans cookies", { permissions: ["tabs"], host_permissions: ["<all_urls>"] });
const SANS_SITES = extension("sans sites", { permissions: ["cookies"] });
const avecVraie = existsSync(join(SOURCE_VRAIE, "manifest.json"));
if (avecVraie) cpSync(SOURCE_VRAIE, join(profil, "extensions-chrome", VRAIE), { recursive: true });

// Chaque site pose deux cookies à son nom, dont un que la page ne peut pas lire (HttpOnly). Le titre
// est numéroté : il distingue deux onglets ouverts à la même adresse.
let visites = 0;
const serveur = createServer((req, res) => {
  if (req.url === "/favicon.ico") return res.writeHead(404).end();
  const site = (req.headers.host || "").split(/[-.]/)[0];
  res.writeHead(200, {
    "Content-Type": "text/html; charset=utf-8",
    "Set-Cookie": [`visible_${site}=factice1; Path=/`, `cache_${site}=factice2; Path=/; HttpOnly; Max-Age=86400`],
  });
  res.end(`<!doctype html><title>visite ${++visites}</title><p>${site}</p>`);
});
await new Promise((r) => serveur.listen(PORT_HTTP, "127.0.0.1", r));

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: UN,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});
const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");
const jusqua = async (test, delai = 15000) => {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    const v = await test();
    if (v) return v;
    await pause(200);
  }
  return null;
};

let barre;
const ipc = (message) => barre.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(message))}), true`);
/** Ouvre la fenêtre de l'extension, y joue `essai`, la referme. */
async function dansLaFenetre(id, essai) {
  await ipc({ m: "chromePopup", id });
  const cible = await jusqua(async () => (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes(id)));
  if (!cible) throw new Error(`la fenêtre de ${id} ne s'ouvre pas`);
  const page = await connecter(cible.webSocketDebuggerUrl);
  try {
    // Le panneau garde la page précédente jusqu'à sa navigation : on attend la nouvelle.
    await page.attendre(`!window.__ancienne && !!globalThis.chrome?.tabs && document.readyState === "complete"`, { delai: 10000, pas: 100 });
    return await essai(page);
  } finally {
    await page.evaluer(`window.__ancienne = true`).catch(() => {});
    page.fermer();
    await ipc({ m: "chromePopup", id });
    await pause(400);
  }
}
const ACTIF = `chrome.tabs.query({ active: true, currentWindow: true })`;
const cookiesDe = (url) => `chrome.cookies.getAll({ url: ${url} }).then((l) => l.map((c) => c.name).sort().join())`;

try {
  await attendreCible(PORT_CDP, HOTE);
  barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  const ids = [COMPLETE, SANS_COOKIES, SANS_SITES, ...(avecVraie ? [VRAIE] : [])];
  await jusqua(() => ids.every((id) => journal().includes(`Ajout de ${id} fait`)));
  await ipc({ m: "nouvelOnglet", url: DEUX });
  await attendreCible(PORT_CDP, "deux.localhost");
  await pause(800);

  console.log("1. l'onglet affiché, pas un autre");
  await dansLaFenetre(COMPLETE, async (p) => {
    ok((await p.evaluer(`${ACTIF}.then((l) => l.map((t) => t.url).join())`)) === DEUX, "deux.localhost affiché : c'est lui");
    ok((await p.evaluer(`${ACTIF}.then(([t]) => ${cookiesDe("t.url")})`)) === "cache_deux,visible_deux", "ses cookies, HttpOnly compris");
  });
  await ipc({ m: "activer", id: 1 });
  await pause(800);
  await dansLaFenetre(COMPLETE, async (p) => {
    ok((await p.evaluer(`${ACTIF}.then((l) => l.map((t) => t.url).join())`)) === UN, "retour sur un.localhost : c'est lui (adresse avec ? et #)");
    for (const [forme, filtre] of [
      ["lastFocusedWindow", `{ active: true, lastFocusedWindow: true }`],
      ["WINDOW_ID_CURRENT", `{ active: true, windowId: chrome.windows.WINDOW_ID_CURRENT }`],
      ["sans fenêtre", `{ active: true }`],
    ]) {
      ok((await p.evaluer(`chrome.tabs.query(${filtre}).then((l) => l.map((t) => t.url).join())`)) === UN, `même réponse : ${forme}`);
    }
    ok((await p.evaluer(`new Promise((r) => chrome.tabs.query({ active: true, currentWindow: true }, (l) => r(l.map((t) => t.url).join())))`)) === UN, "même réponse avec un rappel");
    const tous = await p.evaluer(`chrome.tabs.query({ currentWindow: true }).then((l) => l.map((t) => [t.url, t.active]))`);
    ok(tous.length === 2 && tous.filter((t) => t[1]).length === 1, `la fenêtre a deux onglets, un seul actif, sans la barre ni le rail (${tous.length})`);
    ok((await p.evaluer(`chrome.tabs.query({ active: false }).then((l) => l.map((t) => t.url).join())`)) === DEUX, "active: false rend l'autre");
    ok(/invalid|unexpected|error/i.test(await p.evaluer(`chrome.tabs.query({ inconnu: 1 }).then(() => "", (e) => String(e))`)), "un filtre invalide reste une erreur");
  });

  console.log("2. les permissions restent celles de l'extension");
  await dansLaFenetre(SANS_COOKIES, async (p) => {
    ok((await p.evaluer(`typeof chrome.cookies`)) === "undefined", "sans « cookies » : pas d'accès aux cookies");
  });
  await dansLaFenetre(SANS_SITES, async (p) => {
    ok(!(await p.evaluer(`${ACTIF}.then((l) => l.map((t) => t.url || "").join(""))`)).includes("localhost"), "sans permission de site : l'adresse de l'onglet reste cachée");
    ok((await p.evaluer(cookiesDe(JSON.stringify(UN)))) === "", "sans permission de site : aucun cookie");
  });

  console.log("3. la même adresse dans deux onglets");
  await ipc({ m: "nouvelOnglet", url: DEUX });
  await pause(1800);
  for (const id of [2, 3, 2]) {
    await ipc({ m: "activer", id });
    await pause(800);
    const titres = await dansLaFenetre(COMPLETE, async (p) => p.evaluer(`${ACTIF}.then((l) => l.map((t) => t.title).join())`));
    const attendu = await jusqua(async () => {
      for (const c of (await cibles(PORT_CDP)).filter((t) => t.type === "page" && t.url === DEUX)) {
        const p = await connecter(c.webSocketDebuggerUrl);
        const v = await p.evaluer(`document.visibilityState === "visible" ? document.title : ""`);
        p.fermer();
        if (v) return v;
      }
      return null;
    }, 3000);
    ok(titres === attendu, `onglet ${id} affiché : « ${titres} » (attendu « ${attendu} »)`);
  }

  if (avecVraie) {
    console.log("4. la vraie « Get cookies.txt LOCALLY »");
    await ipc({ m: "activer", id: 1 });
    await pause(800);
    await dansLaFenetre(VRAIE, async (p) => {
      await p.attendre(`document.querySelectorAll("table tbody tr").length > 0`, { delai: 5000, pas: 200, quoi: "la liste des cookies" });
      const lignes = await p.evaluer(`[...document.querySelectorAll("table tbody tr")].map((l) => l.cells[5].textContent).sort().join()`);
      ok(lignes === "cache_un,visible_un", `la liste montre les cookies du site affiché (${lignes})`);
      await p.evaluer(`document.querySelector("#export").click(), true`);
      const fichier = await jusqua(() => p.evaluer(`chrome.downloads.search({ state: "complete" }).then((l) => l[0] && l[0].filename)`), 8000);
      const texte = fichier && existsSync(fichier) ? readFileSync(fichier, "utf8") : "";
      if (!fichier) console.log(`      téléchargements : ${await p.evaluer(`chrome.downloads.search({}).then((l) => JSON.stringify(l.map((d) => [d.state, d.error])))`)}`);
      ok(texte.startsWith("# Netscape HTTP Cookie File"), "« Export » enregistre un fichier Netscape");
      const champs = texte.split("\n").filter((l) => l && !l.startsWith("#")).map((l) => l.split("\t"));
      ok(champs.length === 2 && champs.every((c) => c.length === 7 && c[0] === HOTE), "deux cookies du site, sept champs chacun");
      ok(champs.some((c) => c[5] === "cache_un" && c[6] === "factice2" && Number(c[4]) > Date.now() / 1000), "nom, valeur et échéance exacts");
      if (texte) rmSync(fichier);
    });
  } else {
    console.log("4. (« Get cookies.txt LOCALLY » n'est pas installée ici : non éprouvée)");
  }

  console.log("5. le panneau ne donne pas d'ordre à Trame depuis une extension");
  const ordre = (hote) => `window.ipc.postMessage(JSON.stringify({ m: "nouvelOnglet", url: "http://${hote}.localhost:${PORT_HTTP}/" })), true`;
  const ouvert = (hote, delai) => jusqua(async () => (await cibles(PORT_CDP)).some((t) => t.url.includes(`//${hote}.localhost`)), delai);
  await dansLaFenetre(COMPLETE, async (p) => {
    await p.evaluer(ordre("ordre-extension"));
    ok(!(await ouvert("ordre-extension", 3000)), "une extension n'ouvre pas d'onglet par window.ipc");
    // L'extension mène le panneau sur un site : ce site n'a pas plus de droits qu'elle.
    await p.evaluer(`location.href = "http://panneau.localhost:${PORT_HTTP}/", true`);
    await p.attendre(`location.hostname === "panneau.localhost" && document.readyState === "complete"`, { delai: 8000, pas: 100 });
    await p.evaluer(ordre("ordre-site"));
    ok(!(await ouvert("ordre-site", 3000)), "un site chargé dans le panneau non plus");
  });
  await ipc({ m: "ouvrir", action: { type: "commande", id: "favoris" } });
  // Remplace la réception de l'état par une oreille, puis provoque un envoi.
  const ecouter = async (p) => {
    await p.evaluer(`window.recu = "", window.trame = { etat: (e) => { window.recu += JSON.stringify(e); }, budget: (b) => { window.recu += JSON.stringify(b); }, toast() {} }, true`);
    await ipc({ m: "pret" });
    await pause(1500);
    return p.evaluer(`window.recu`);
  };
  const favoris = await connecter((await attendreCible(PORT_CDP, "favoris.html")).webSocketDebuggerUrl);
  await favoris.attendre(`location.pathname === "/favoris.html" && document.readyState === "complete" && !!window.ipc`, { delai: 8000, pas: 100 });
  await favoris.evaluer(ordre("ordre-interne"));
  ok(await ouvert("ordre-interne", 8000), "le volet des favoris, page de Trame, garde ses droits");
  ok((await ecouter(favoris)).includes(HOTE), "et reçoit toujours l'état de Trame");
  favoris.fermer();
  // La commande bascule : la première referme les favoris, la seconde ouvre « Masquer ».
  await ipc({ m: "ouvrir", action: { type: "commande", id: "zap" } });
  await pause(400);
  await ipc({ m: "ouvrir", action: { type: "commande", id: "zap" } });
  const zap = await connecter((await attendreCible(PORT_CDP, "zap.html")).webSocketDebuggerUrl);
  await zap.attendre(`location.pathname === "/zap.html" && document.readyState === "complete" && !!window.trame`, { delai: 8000, pas: 100 });
  ok((await ecouter(zap)).includes(HOTE), "le volet « Masquer » aussi");
  zap.fermer();

  console.log("6. un onglet privé reste invisible");
  await ipc({ m: "prive" });
  await pause(2500);
  await ipc({ m: "naviguer", url: SECRET });
  await attendreCible(PORT_CDP, "prive.localhost");
  await pause(800);
  await dansLaFenetre(COMPLETE, async (p) => {
    ok(!(await p.evaluer(`Promise.all([${ACTIF}, chrome.tabs.query({})]).then((l) => JSON.stringify(l))`)).includes("prive.localhost"), "ni l'onglet privé affiché, ni son adresse");
    ok((await p.evaluer(cookiesDe(JSON.stringify(SECRET)))) === "", "aucun cookie de la navigation privée");
  });
  await dansLaFenetre(SANS_SITES, async (p) => {
    const recu = await ecouter(p);
    ok(recu === "", `l'extension ne reçoit rien de l'état de Trame (${recu.length} caractères)`);
  });
} catch (e) {
  ok(false, e.message);
}
barre?.fermer();

try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  /* deja parti */
}
serveur.close();
await pause(1500);
try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
