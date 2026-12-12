/**
 * Éprouve les onglets épinglés (variante 1A) et le volet des favoris (variante 2B) dans la
 * **vraie application** (2026-12-12, docs/maquettes/epingles-favoris.html).
 *
 *   1. Trame d'essai cachée (`TRAME_CACHEE`), profil jetable, port CDP ;
 *   2. épinglés : tuile avec non-lus, hors des fils, réveillée au démarrage, épingler par le
 *      message du menu, « fermer le fil » et Ctrl+W ne la ferment pas, désépingler ;
 *   3. volet des favoris : ouverture (message et Ctrl+Maj+O), tri, recherche, croix, dossiers,
 *      renommer (double-clic + frappe), ranger (dépôt sur un dossier), supprimer (deux clics),
 *      Échap ; fichiers du profil relus.
 *
 * Usage : node outils/eprouver-epingles-favoris.mjs [--exe chemin]
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9343);
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
// `--capture <dossier>` : le rail et ses tuiles, le volet des favoris.
const j = args.indexOf("--capture");
const CAPTURE = j >= 0 ? args[j + 1] : null;
async function capturer(cdp, nom) {
  if (!CAPTURE) return;
  fs.mkdirSync(CAPTURE, { recursive: true });
  const { data } = await cdp.envoyer("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.join(CAPTURE, nom), Buffer.from(data, "base64"));
}

const T = 1_700_000_000_000;
const SESSION = {
  onglets: [
    { id: 1, url: "https://example.com/mail", titre: "Boîte de réception (3) — Messagerie", fil: 1, cree_le: T, epingle: true },
    { id: 2, url: "trame://localhost/reglages.html", titre: "Réglages", fil: 1, cree_le: T + 1 },
    { id: 3, url: "https://example.org/article", titre: "Article A", fil: 1, cree_le: T + 2 },
  ],
  fils: [{ id: 1, nom: "Mélange", auto_nom: false, cree_le: T }],
  actif: 2,
  prochain_onglet: 4,
  prochain_fil: 2,
};
const FAVORIS = [
  { url: "https://example.com/rust", titre: "Rust — The Book", ajoute_le: T + 1, dossier: "Code" },
  { url: "https://example.com/wiki", titre: "Wikipédia — Accueil", ajoute_le: T + 2, dossier: "" },
  { url: "https://example.com/esp", titre: "ESPHome — Getting started", ajoute_le: T + 3, dossier: "Domotique" },
];

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.attente = new Map();
    ws.addEventListener("message", (e) => {
      const m = JSON.parse(e.data);
      if (m.id && this.attente.has(m.id)) {
        const { ok, ko } = this.attente.get(m.id);
        this.attente.delete(m.id);
        m.error ? ko(new Error(JSON.stringify(m.error))) : ok(m.result);
      }
    });
  }
  envoyer(method, params = {}) {
    const id = ++this.id;
    return new Promise((ok, ko) => {
      this.attente.set(id, { ok, ko });
      this.ws.send(JSON.stringify({ id, method, params }));
      setTimeout(() => {
        if (this.attente.has(id)) {
          this.attente.delete(id);
          ko(new Error(`CDP ${method} : pas de reponse`));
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
        /* page en cours de chargement */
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
async function cibles() {
  try {
    return await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
  } catch {
    return [];
  }
}
async function attendreCible(contient, delai = 45000) {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    const c = (await cibles()).find((t) => t.type === "page" && t.url.includes(contient));
    if (c) return c;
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
function verifier(ok, libelle, detail = "") {
  ok ? reussis++ : rates++;
  console.log(`  ${ok ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}
const lireJson = (f) => {
  try {
    return JSON.parse(fs.readFileSync(f, "utf8"));
  } catch {
    return null;
  }
};
async function attendreFichier(f, test, delai = 8000) {
  const fin = Date.now() + delai;
  let v = null;
  while (Date.now() < fin) {
    v = lireJson(f);
    if (v && test(v)) return v;
    await pause(300);
  }
  return v;
}

async function principale() {
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-epingles-"));
  fs.writeFileSync(path.join(profil, "session.json"), JSON.stringify(SESSION, null, 2));
  fs.writeFileSync(path.join(profil, "favoris.json"), JSON.stringify(FAVORIS, null, 2));
  fs.writeFileSync(path.join(profil, "favoris-dossiers.json"), JSON.stringify(["Domotique", "Code"]));
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: "ignore",
  });
  const journal = () => fs.readFileSync(path.join(profil, "trame.log"), "utf8");
  const ws = [];
  try {
    const rail = await connecter((await attendreCible("surface=rail")).webSocketDebuggerUrl);
    const barre = await connecter((await attendreCible("surface=barre")).webSocketDebuggerUrl);
    ws.push(rail, barre);
    await rail.attendre(`document.querySelectorAll("#epingles .tuile-epingle").length === 1`, "la tuile de l'épinglé", 30000);
    const ipc = (o) => rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(o))})`);

    console.log("Onglets épinglés");
    const t = await rail.evaluer(`({
      nonLus: (document.querySelector("#epingles .non-lus") || {}).textContent,
      dansFils: !!document.querySelector('#fils .onglet[data-onglet="1"]'),
      autres: document.querySelectorAll("#fils .onglet").length,
    })`);
    verifier(t.nonLus === "3", "la tuile montre les 3 non-lus du titre", JSON.stringify(t));
    verifier(!t.dansFils && t.autres === 2, "l'épinglé n'est plus dans son fil, les deux autres oui");
    await rail.attendre(`!document.querySelector("#epingles .tuile-epingle.endormi")`, "épinglé réveillé au démarrage", 12000).catch(() => {});
    verifier(/onglet 1 : épinglé, réveillé au démarrage/.test(journal()), "l'épinglé est réveillé au démarrage (sans être affiché)");

    await ipc({ m: "epingler", id: 3, actif: true });
    await rail.attendre(`document.querySelectorAll("#epingles .tuile-epingle").length === 2 && !document.querySelector('#fils .onglet[data-onglet="3"]')`, "épingler l'onglet 3");
    verifier(true, "« Épingler » fait une tuile et sort l'onglet de son fil");
    await capturer(rail, "rail-epingles.png");

    await ipc({ m: "filFermer", id: 1 });
    await rail.attendre(`!document.querySelector('#fils .onglet[data-onglet="2"]')`, "fermer le fil");
    await pause(600);
    verifier(await rail.evaluer(`document.querySelectorAll("#epingles .tuile-epingle").length === 2`), "« fermer le fil » laisse les épinglés");

    await ipc({ m: "activer", id: 1 });
    await rail.attendre(`!!document.querySelector('#epingles .tuile-epingle.actif[data-onglet="1"]')`, "tuile 1 affichée");
    await rail.touche("w", "KeyW", 2, 87);
    await pause(1500);
    verifier(await rail.evaluer(`!!document.querySelector('#epingles .tuile-epingle[data-onglet="1"]')`), "Ctrl+W ne ferme pas un épinglé");
    verifier(/Désépingler.*pour pouvoir le fermer/.test(journal()), "et dit comment faire");

    await ipc({ m: "epingler", id: 3, actif: false });
    await rail.attendre(`!!document.querySelector('#fils .onglet[data-onglet="3"]') && document.querySelectorAll("#epingles .tuile-epingle").length === 1`, "désépingler");
    verifier(true, "« Désépingler » le remet dans son fil");
    const session = await attendreFichier(path.join(profil, "session.json"), (s) => s.onglets.some((o) => o.id === 1 && o.epingle));
    verifier(session && session.onglets.find((o) => o.id === 1).epingle && !session.onglets.find((o) => o.id === 3).epingle, "session.json garde l'épingle");

    console.log("Volet des favoris");
    await ipc({ m: "voletFavoris" });
    const volet = await connecter((await attendreCible("favoris.html")).webSocketDebuggerUrl);
    ws.push(volet);
    await volet.attendre(`document.querySelectorAll(".fav").length === 3`, "les 3 favoris");
    const ordre = await volet.evaluer(`[...document.querySelectorAll(".fav .titre")].map((n) => n.textContent)`);
    await capturer(volet, "volet-favoris.png");
    verifier(ordre[0].startsWith("ESPHome") && ordre[2].startsWith("Rust"), "plus récents d'abord", JSON.stringify(ordre));
    const etoile = await barre.evaluer(`(() => { const e = document.getElementById("btn-favori"); const r = e.getBoundingClientRect(); const c = document.getElementById("couture").getBoundingClientRect(); return { allumee: e.classList.contains("volet-ouvert"), position: getComputedStyle(e).position, aDroite: r.left > c.left + c.width / 2 }; })()`);
    verifier(etoile.allumee && etoile.position !== "absolute" && etoile.aDroite, "l'étoile montre le volet ouvert, et reste à sa place (à droite de l'adresse)", JSON.stringify(etoile));
    verifier(await volet.evaluer(`document.activeElement && document.activeElement.id === "recherche"`), "le curseur est dans la recherche");
    verifier(await volet.evaluer(`getComputedStyle(document.getElementById("effacer")).display === "none"`), "pas de croix tant que la recherche est vide");

    await volet.envoyer("Input.insertText", { text: "rust" });
    await volet.attendre(`document.querySelectorAll(".fav").length === 1 && !!document.querySelector(".fav mark")`, "« rust »");
    verifier(true, "la recherche ne garde que « Rust », surligné");
    await volet.evaluer(`document.getElementById("effacer").click()`);
    await volet.attendre(`document.querySelectorAll(".fav").length === 3`, "la croix");
    verifier(true, "la croix remet les 3 favoris");
    await volet.evaluer(`[...document.querySelectorAll(".puce")].find((p) => p.dataset.dossier === "Code").click()`);
    await volet.attendre(`document.querySelectorAll(".fav").length === 1`, "dossier Code");
    verifier(true, "la puce « Code » ne montre que son favori");
    await volet.evaluer(`[...document.querySelectorAll(".puce")].find((p) => p.dataset.dossier === "*").click()`);
    await volet.attendre(`document.querySelectorAll(".fav").length === 3`, "Tous");

    // Renommer : double-clic sur le titre, vraie frappe, Entrée.
    await volet.evaluer(`[...document.querySelectorAll(".fav")].find((f) => f.dataset.url.endsWith("/wiki")).querySelector(".titre").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }))`);
    await volet.attendre(`document.activeElement && document.activeElement.tagName === "INPUT" && document.activeElement.closest(".titre")`, "champ de renommage");
    await volet.touche("a", "KeyA", 2, 65);
    await volet.envoyer("Input.insertText", { text: "Wikipédia FR" });
    await volet.touche("Enter", "Enter", 0, 13);
    const renomme = await attendreFichier(path.join(profil, "favoris.json"), (f) => f.some((x) => x.titre === "Wikipédia FR"));
    verifier(renomme && renomme.some((x) => x.titre === "Wikipédia FR"), "renommer d'un double-clic, écrit dans favoris.json");

    // Ranger : dépôt du favori Wikipédia sur la puce « Domotique ».
    await volet.evaluer(`(() => {
      const d = new DataTransfer(); d.setData("text/plain", "https://example.com/wiki");
      const p = [...document.querySelectorAll(".puce")].find((x) => x.dataset.dossier === "Domotique");
      p.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: d }));
    })()`);
    const range = await attendreFichier(path.join(profil, "favoris.json"), (f) => f.some((x) => x.url.endsWith("/wiki") && x.dossier === "Domotique"));
    verifier(range && range.find((x) => x.url.endsWith("/wiki")).dossier === "Domotique", "glisser sur un dossier l'y range");

    // Supprimer : deux clics.
    const sel = `[...document.querySelectorAll(".fav")].find((f) => f.dataset.url.endsWith("/rust")).querySelector(".supprimer")`;
    await volet.evaluer(`${sel}.click()`);
    const demande = await volet.evaluer(`${sel}.textContent`);
    await volet.evaluer(`${sel}.click()`);
    const supprime = await attendreFichier(path.join(profil, "favoris.json"), (f) => f.length === 2);
    verifier(demande === "Supprimer ?" && supprime && supprime.length === 2, "supprimer demande d'abord, puis supprime au second clic");

    // Ouvrir : clic sur une ligne = l'onglet du favori.
    await volet.evaluer(`[...document.querySelectorAll(".fav")].find((f) => f.dataset.url.endsWith("/esp")).click()`);
    const ouvert = await attendreFichier(path.join(profil, "session.json"), (s) => s.onglets.some((o) => o.url === "https://example.com/esp"));
    verifier(ouvert && ouvert.onglets.some((o) => o.url === "https://example.com/esp"), "un clic ouvre le favori dans un onglet");

    // Échap ferme le volet ; Ctrl+Maj+O le rouvre.
    await volet.evaluer(`document.activeElement && document.activeElement.blur()`);
    await volet.touche("Escape", "Escape", 0, 27);
    await barre.attendre(`!document.getElementById("btn-favori").classList.contains("volet-ouvert")`, "Échap ferme le volet");
    verifier(true, "Échap ferme le volet");
    await rail.touche("O", "KeyO", 2 | 8, 79);
    await barre.attendre(`document.getElementById("btn-favori").classList.contains("volet-ouvert")`, "Ctrl+Maj+O rouvre le volet");
    verifier(true, "Ctrl+Maj+O rouvre le volet");
  } finally {
    for (const c of ws) {
      try {
        c.ws.close();
      } catch {
        /* deja ferme */
      }
    }
    spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
    await pause(1500);
    try {
      fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
    } catch (e) {
      console.warn(`(profil gardé : ${profil} — ${e.code || e.message})`);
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
