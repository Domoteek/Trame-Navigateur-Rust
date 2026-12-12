/**
 * Éprouve le filtre du rail (Ctrl+Maj+F) et « Ranger par site » dans la **vraie application**
 * (demande du 2026-12-11, variantes 1C et 2B de docs/maquettes/rail-filtre.html).
 *
 *   1. Trame d'essai cachée (`TRAME_CACHEE`), profil jetable, port CDP ;
 *   2. une session de cinq groupes : deux « github.com », un « Achats Amazon » renommé à la main
 *      et un « amazon.fr », un groupe qui mêle deux sites ;
 *   3. le filtre : vraie frappe (CDP Input), surlignage, onglets estompés, Entrée ouvre ;
 *      Ctrl+Maj+F met le curseur dans le champ, Échap vide ;
 *   4. « Ranger par site » : aperçu, Ranger (5 → 3 groupes, nom à la main gardé), Défaire ;
 *   5. un accès rapide vers GitHub (nouvel onglet sans groupe imposé) rejoint le groupe GitHub.
 *
 * Usage : node outils/eprouver-filtre-rail.mjs [--exe chemin] [--voir]
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const option = (nom, defaut) => {
  const i = args.indexOf(`--${nom}`);
  return i >= 0 && args[i + 1] ? args[i + 1] : defaut;
};
const EXE = path.resolve(RACINE, option("exe", path.join("target", "release", "trame.exe")));
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9341);
const VOIR = args.includes("--voir");
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
// `--capture <dossier>` : images du rail filtré et de l'aperçu, pour juger l'aspect.
const CAPTURE = option("capture", null);
async function capturer(cdp, nom) {
  if (!CAPTURE) return;
  fs.mkdirSync(CAPTURE, { recursive: true });
  const { data } = await cdp.envoyer("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.join(CAPTURE, nom), Buffer.from(data, "base64"));
}

const T = 1_700_000_000_000;
const MAINTENANT = Date.now();
// `dernier_focus` : l'onglet 4 vu il y a 10 min, le 1 il y a une heure, les autres jamais.
const VUS = { 4: MAINTENANT - 10 * 60_000, 1: MAINTENANT - 3600_000 };
const onglet = (id, url, titre, fil) => ({ id, url, titre, fil, cree_le: T + id, dernier_focus: VUS[id] || 0 });
const fil = (id, nom, auto_nom) => ({ id, nom, auto_nom, cree_le: T + id });
const SESSION = {
  onglets: [
    onglet(1, "https://github.com/alpha", "Repo alpha", 1),
    onglet(2, "https://github.com/beta", "Issue beta", 2),
    onglet(3, "https://www.amazon.fr/panier", "Panier", 3),
    onglet(4, "https://www.amazon.fr/commandes", "Vos commandes", 4),
    onglet(5, "trame://localhost/reglages.html", "Réglages", 5),
    onglet(6, "https://example.com/wled", "Contrôleur WLED", 5),
  ],
  fils: [fil(1, "github.com", true), fil(2, "github.com", true), fil(3, "Achats Amazon", false), fil(4, "amazon.fr", true), fil(5, "Mélange", false)],
  actif: 5,
  prochain_onglet: 7,
  prochain_fil: 6,
};
const ACCES = [{ url: "https://github.com/", titre: "GitHub", ajoute_le: T, rail: true }];

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.attente = new Map();
    ws.addEventListener("message", (e) => {
      const m = JSON.parse(e.data);
      if (m.id && this.attente.has(m.id)) {
        const { resoudre, rejeter } = this.attente.get(m.id);
        this.attente.delete(m.id);
        if (m.error) rejeter(new Error(JSON.stringify(m.error)));
        else resoudre(m.result);
      }
    });
  }
  envoyer(method, params = {}) {
    const id = ++this.id;
    return new Promise((resoudre, rejeter) => {
      this.attente.set(id, { resoudre, rejeter });
      this.ws.send(JSON.stringify({ id, method, params }));
      setTimeout(() => {
        if (this.attente.has(id)) {
          this.attente.delete(id);
          rejeter(new Error(`CDP ${method} : pas de reponse`));
        }
      }, 20000);
    });
  }
  async evaluer(expression) {
    const r = await this.envoyer("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(`page : ${r.exceptionDetails.text} ${r.exceptionDetails.exception?.description || ""}`);
    return r.result.value;
  }
  async attendre(expression, quoi, delai = 10000) {
    const fin = Date.now() + delai;
    while (Date.now() < fin) {
      try {
        if (await this.evaluer(expression)) return true;
      } catch {
        /* page en cours de rechargement */
      }
      await pause(200);
    }
    throw new Error(`attente expiree : ${quoi}`);
  }
  async touche(key, code, modifiers = 0, keyCode = 0) {
    for (const type of ["rawKeyDown", "keyUp"]) {
      await this.envoyer("Input.dispatchKeyEvent", { type, key, code, modifiers, windowsVirtualKeyCode: keyCode });
    }
  }
}

async function attendreCible(contient, delai = 45000) {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    try {
      const c = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find((t) => t.type === "page" && t.url.includes(contient));
      if (c) return c;
    } catch {
      /* pas encore demarree */
    }
    await pause(400);
  }
  throw new Error(`aucune cible CDP ne contient ${contient}`);
}
const connecter = (url) =>
  new Promise((ok, ko) => {
    const ws = new WebSocket(url);
    ws.addEventListener("open", () => ok(new Cdp(ws)));
    ws.addEventListener("error", () => ko(new Error(`WebSocket refuse : ${url}`)));
  });

let reussis = 0;
let rates = 0;
function verifier(condition, libelle, detail = "") {
  if (condition) reussis++;
  else rates++;
  console.log(`  ${condition ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}

const NB_FILS = `document.querySelectorAll("#fils .fil").length`;
const NOMS = `JSON.stringify([...document.querySelectorAll("#fils .fil")].map((f) => (f.querySelector(".fil-nom") || {}).textContent || "(seul)"))`;

async function principale() {
  if (!fs.existsSync(EXE)) {
    console.error(`Binaire absent : ${EXE}`);
    process.exit(2);
  }
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-filtre-"));
  fs.writeFileSync(path.join(profil, "session.json"), JSON.stringify(SESSION, null, 2), "utf8");
  fs.writeFileSync(path.join(profil, "acces.json"), JSON.stringify(ACCES, null, 2), "utf8");
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: {
      ...process.env,
      TRAME_PROFIL: profil,
      ...(VOIR ? {} : { TRAME_CACHEE: "1" }),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    },
    stdio: "ignore",
  });
  let cdp = null;
  try {
    cdp = await connecter((await attendreCible("surface=rail")).webSocketDebuggerUrl);
    await cdp.envoyer("Runtime.enable");
    await cdp.attendre(`${NB_FILS} === 5`, "les cinq groupes du rail", 30000);
    console.log("Filtre du rail");

    // Vraie frappe dans le champ.
    await cdp.evaluer(`document.getElementById("filtre-rail-champ").focus()`);
    await cdp.envoyer("Input.insertText", { text: "beta" });
    await cdp.attendre(`document.querySelectorAll("#fils .onglet.trouve").length === 1`, "un seul onglet trouvé pour « beta »");
    const vue = await cdp.evaluer(`({
      trouve: document.querySelector("#fils .onglet.trouve").dataset.onglet,
      mark: (document.querySelector("#fils .onglet.trouve mark") || {}).textContent,
      lignes: document.querySelectorAll("#fils .onglet").length,
      groupes: document.querySelectorAll("#fils .fil").length,
      compte: document.getElementById("filtre-rail-compte").textContent,
      ailleurs: !!document.querySelector("#fils .filtre-ailleurs"),
      choisi: (document.querySelector("#fils .onglet.choisi") || {}).dataset?.onglet,
    })`);
    await capturer(cdp, "rail-filtre.png");
    verifier(vue.trouve === "2", "« beta » trouve l'onglet 2", JSON.stringify(vue));
    verifier(vue.mark === "beta", "le mot est surligné");
    verifier(vue.lignes === 1 && vue.groupes === 1, "le rail ne garde que l'onglet trouvé et son groupe", `${vue.lignes} onglet(s), ${vue.groupes} groupe(s)`);
    verifier(vue.compte === "1 onglet", "le compte s'affiche dans le champ");
    verifier(vue.ailleurs, "la ligne « chercher aussi dans la Couture » est là");
    verifier(vue.choisi === "2", "le premier trouvé est choisi");

    // La croix vide le champ, le rail revient entier, le curseur reste dans le champ.
    verifier(await cdp.evaluer(`!document.getElementById("filtre-rail-effacer").hidden`), "la croix apparaît quand le champ est rempli");
    await cdp.evaluer(`document.getElementById("filtre-rail-effacer").click()`);
    await cdp.attendre(`document.getElementById("filtre-rail-champ").value === "" && document.querySelectorAll("#fils .onglet").length === 6`, "la croix vide le filtre");
    const apresCroix = await cdp.evaluer(`({ focus: document.activeElement && document.activeElement.id, cachee: document.getElementById("filtre-rail-effacer").hidden })`);
    verifier(apresCroix.focus === "filtre-rail-champ" && apresCroix.cachee, "la croix vide le champ, remet le rail et garde le curseur", JSON.stringify(apresCroix));

    // Plusieurs mots, accents ignorés : « controleur wled » trouve « Contrôleur WLED ».
    await cdp.envoyer("Input.insertText", { text: "controleur wled" });
    await cdp.attendre(`(document.querySelector("#fils .onglet.trouve") || {}).dataset?.onglet === "6"`, "« controleur wled » trouve l'onglet 6");
    verifier(true, "plusieurs mots, accents ignorés");

    // Entrée ouvre le choisi, vide le filtre.
    await cdp.touche("Enter", "Enter", 0, 13);
    await cdp.attendre(`(document.querySelector("#fils .onglet.actif") || {}).dataset?.onglet === "6" && document.querySelectorAll("#fils .onglet").length === 6`, "Entrée active l'onglet 6 et remet le rail");
    verifier(true, "Entrée ouvre l'onglet et remet le rail entier");

    // Ctrl+Maj+F depuis le rail (raccourcis.js -> hôte -> focusFiltre), puis Échap vide.
    await cdp.evaluer(`document.activeElement && document.activeElement.blur()`);
    await cdp.touche("F", "KeyF", 2 | 8, 70);
    await cdp.attendre(`document.activeElement && document.activeElement.id === "filtre-rail-champ"`, "Ctrl+Maj+F met le curseur dans le filtre", 5000);
    verifier(true, "Ctrl+Maj+F met le curseur dans le filtre");
    await cdp.envoyer("Input.insertText", { text: "amazon" });
    await cdp.attendre(`document.querySelectorAll("#fils .onglet.trouve").length === 2`, "« amazon » trouve deux onglets");
    await cdp.touche("Escape", "Escape", 0, 27);
    await cdp.attendre(`document.getElementById("filtre-rail-champ").value === "" && document.querySelectorAll("#fils .onglet").length === 6`, "Échap vide le filtre");
    verifier(true, "Échap vide le filtre et remet le rail");

    console.log("Ranger par site");
    const bouton = await cdp.evaluer(`!document.getElementById("btn-ranger-site").hidden`);
    verifier(bouton, "le bouton « Ranger par site » est visible");
    await cdp.evaluer(`document.getElementById("btn-ranger-site").click()`);
    const apercu = await cdp.evaluer(`[...document.querySelectorAll("#ranger-site .rs-vers")].map((n) => n.textContent)`);
    verifier(apercu.length === 2 && apercu.includes("Achats Amazon · 2 onglets") && apercu.includes("github.com · 2 onglets"), "l'aperçu propose GitHub et Amazon, nom à la main gardé", JSON.stringify(apercu));
    await capturer(cdp, "rail-ranger-apercu.png");
    await cdp.evaluer(`document.querySelector("#ranger-site .rs-ok").click()`);
    await cdp.attendre(`${NB_FILS} === 3`, "5 groupes deviennent 3");
    await capturer(cdp, "rail-range.png");
    const noms = JSON.parse(await cdp.evaluer(NOMS));
    verifier(noms.includes("github.com") && noms.includes("Achats Amazon") && noms.includes("Mélange"), "5 groupes → 3, noms justes", JSON.stringify(noms));
    verifier(await cdp.evaluer(`!document.getElementById("ranger-defaire").hidden && document.getElementById("btn-ranger-site").hidden`), "« Défaire » proposé, bouton retiré (plus rien à ranger)");

    await cdp.evaluer(`document.getElementById("ranger-defaire-btn").click()`);
    await cdp.attendre(`${NB_FILS} === 5`, "Défaire rend les 5 groupes");
    const nomsDefaits = JSON.parse(await cdp.evaluer(NOMS));
    verifier(nomsDefaits.includes("Achats Amazon") && nomsDefaits.includes("Mélange"), "Défaire rend les 5 groupes et leurs noms", JSON.stringify(nomsDefaits));

    console.log("Accès rapide vers un site déjà groupé");
    await cdp.evaluer(`document.getElementById("btn-ranger-site").click()`);
    await cdp.evaluer(`document.querySelector("#ranger-site .rs-ok").click()`);
    await cdp.attendre(`${NB_FILS} === 3`, "rangé de nouveau");
    await cdp.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "accesOuvrir", url: "https://github.com/", nouveau: true }))`);
    await cdp.attendre(`document.querySelectorAll("#fils .onglet").length === 7`, "l'onglet de l'accès rapide est ouvert");
    const github = await cdp.evaluer(`(() => {
      const f = [...document.querySelectorAll("#fils .fil")].find((x) => (x.querySelector(".fil-nom") || {}).textContent === "github.com");
      return { groupes: ${NB_FILS}, dansGithub: f ? f.querySelectorAll(".onglet").length : 0 };
    })()`);
    verifier(github.groupes === 3 && github.dansGithub === 3, "GitHub ouvert par l'accès rapide rejoint le groupe github.com", JSON.stringify(github));

    console.log("Récents");
    await cdp.evaluer(`document.getElementById("btn-recents").click()`);
    await cdp.attendre(`document.querySelectorAll("#fils .recents .onglet").length === 7`, "la vue Récents montre les 7 onglets");
    await capturer(cdp, "rail-recents.png");
    const ordre = await cdp.evaluer(`[...document.querySelectorAll("#fils .recents .onglet")].map((l) => Number(l.dataset.onglet))`);
    const sousTitre = await cdp.evaluer(`document.querySelector('#fils .recents .onglet[data-onglet="4"] .domaine').textContent`);
    // L'onglet affiché (celui que l'accès rapide vient d'ouvrir) passe devant tous les autres.
    const affiche = await cdp.evaluer(`Number(document.querySelector("#fils .onglet.actif").dataset.onglet)`);
    verifier(ordre[0] === affiche && ordre.indexOf(4) < ordre.indexOf(1) && ordre.indexOf(1) < ordre.indexOf(2), "du plus récemment vu au plus ancien (affiché d'abord, 10 min, 1 h, jamais)", `affiché ${affiche}, ordre ${JSON.stringify(ordre)}`);
    verifier(/10 min · amazon\.fr · Achats Amazon/.test(sousTitre), "chaque ligne dit quand, le site et le fil", sousTitre);
    verifier(await cdp.evaluer(`document.getElementById("btn-recents").classList.contains("ouvert") && !document.querySelector("#fils .fil")`), "le bouton est allumé, plus de groupes");
    await cdp.evaluer(`document.getElementById("btn-recents").click()`);
    await cdp.attendre(`${NB_FILS} === 3 && !document.querySelector("#fils .recents")`, "un second clic rend le rail habituel");
    verifier(true, "un second clic rend le rail habituel");

    console.log("Fermer les copies");
    await cdp.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "nouvelOnglet", url: "https://github.com/alpha" }))`);
    await cdp.attendre(`document.querySelectorAll("#fils .onglet").length === 8`, "une copie de « Repo alpha » est ouverte");
    await cdp.attendre(`document.querySelectorAll("#fils .marque-mini.double").length === 2`, "les deux copies portent ×2");
    await capturer(cdp, "rail-copies.png");
    await cdp.evaluer(`document.querySelector('#fils .onglet[data-onglet="1"] .marque-mini.double').click()`);
    await cdp.attendre(`document.querySelectorAll("#fils .onglet").length === 7 && !document.querySelector("#fils .marque-mini.double")`, "la copie est fermée");
    const reste = await cdp.evaluer(`({ un: !!document.querySelector('#fils .onglet[data-onglet="1"]'), message: document.getElementById("ranger-defaire-txt").textContent })`);
    verifier(reste.un && /1 copie fermée/.test(reste.message), "un clic sur ×2 garde cet onglet et ferme l'autre", JSON.stringify(reste));

    // Persistance : la session écrite garde le rangement.
    const fichier = path.join(profil, "session.json");
    const fin = Date.now() + 15000;
    let fils = 0;
    while (Date.now() < fin) {
      try {
        fils = JSON.parse(fs.readFileSync(fichier, "utf8")).fils.length;
      } catch {
        fils = 0;
      }
      if (fils === 3) break;
      await pause(500);
    }
    verifier(fils === 3, "session.json garde les 3 groupes", `${fils}`);
  } finally {
    try {
      cdp?.ws.close();
    } catch {
      /* deja ferme */
    }
    spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
    await pause(1500);
    try {
      fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
    } catch (e) {
      console.warn(`(profil de test garde : ${profil} — ${e.code || e.message})`);
    }
  }
  console.log(`\n${reussis}/${reussis + rates} vérifications`);
  return rates === 0;
}

principale()
  .then((ok) => process.exit(ok ? 0 : 1))
  .catch((e) => {
    console.error(`ECHEC : ${e.message}`);
    process.exit(1);
  });
