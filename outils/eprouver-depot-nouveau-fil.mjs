/**
 * Éprouve « Déposer ici pour ouvrir un nouveau fil » sur le vrai binaire (2026-12-12, constat de
 * Clément : « ne fonctionne pas »).
 *
 * Trame cachée, un fil de trois onglets ; on glisse un onglet sur la zone de dépôt par de VRAIS
 * événements de glisser (CDP `Input.dispatchDragEvent`, comme la souris), puis on relit le rail
 * et la session : l'onglet doit être dans un fil neuf, visible, à l'écran.
 *
 * Usage : node outils/eprouver-depot-nouveau-fil.mjs [--exe chemin] [--capture dossier]
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const option = (nom) => (args.indexOf(`--${nom}`) >= 0 ? args[args.indexOf(`--${nom}`) + 1] : null);
const EXE = path.resolve(RACINE, option("exe") || path.join("target", "release", "trame.exe"));
const CAPTURE = option("capture");
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9347);
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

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
      setTimeout(() => this.attente.has(id) && (this.attente.delete(id), ko(new Error(`CDP ${method}`))), 20000);
    });
  }
  async evaluer(expression) {
    const r = await this.envoyer("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.text);
    return r.result.value;
  }
}
async function attendreCible(contient, delai = 45000) {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    try {
      const c = (await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json()).find((t) => t.type === "page" && t.url.includes(contient));
      if (c) return c;
    } catch {
      /* pas encore là */
    }
    await pause(400);
  }
  throw new Error(`aucune cible ${contient}`);
}
const connecter = (url) =>
  new Promise((ok, ko) => {
    const ws = new WebSocket(url);
    ws.addEventListener("open", () => ok(new Cdp(ws)));
    ws.addEventListener("error", () => ko(new Error(url)));
  });

let reussis = 0;
let rates = 0;
function verifier(ok, libelle, detail = "") {
  ok ? reussis++ : rates++;
  console.log(`  ${ok ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}

/** Un vrai glisser de la souris, de `de` à `a` (coordonnées du rail). */
async function glisser(cdp, de, a) {
  await cdp.envoyer("Input.setInterceptDrags", { enabled: true });
  let donnees = null;
  cdp.ws.addEventListener("message", function ecoute(e) {
    const m = JSON.parse(e.data);
    if (m.method === "Input.dragIntercepted") {
      donnees = m.params.data;
      cdp.ws.removeEventListener("message", ecoute);
    }
  });
  await cdp.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: de.x, y: de.y });
  await cdp.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: de.x, y: de.y, button: "left", buttons: 1, clickCount: 1 });
  for (let i = 1; i <= 6; i++) {
    await cdp.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: de.x, y: de.y + i * 4, button: "left", buttons: 1 });
    await pause(30);
  }
  for (let n = 0; n < 40 && !donnees; n++) await pause(50);
  if (!donnees) throw new Error("le rail n'a pas commencé de glisser (dragstart absent)");
  await cdp.envoyer("Input.dispatchDragEvent", { type: "dragEnter", x: a.x, y: a.y, data: donnees });
  await cdp.envoyer("Input.dispatchDragEvent", { type: "dragOver", x: a.x, y: a.y, data: donnees });
  await pause(100);
  await cdp.envoyer("Input.dispatchDragEvent", { type: "drop", x: a.x, y: a.y, data: donnees });
  await cdp.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: a.x, y: a.y, button: "left", buttons: 0, clickCount: 1 });
  await cdp.envoyer("Input.setInterceptDrags", { enabled: false });
}

async function principale() {
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-depot-"));
  const T = 1_700_000_000_000;
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({
      onglets: [
        { id: 1, url: "trame://localhost/reglages.html", titre: "Réglages", fil: 1, cree_le: T },
        { id: 2, url: "https://example.com/a", titre: "Page A", fil: 1, cree_le: T + 1 },
        { id: 3, url: "https://example.org/b", titre: "Page B", fil: 1, cree_le: T + 2 },
        // Un long fil en dessous : comme chez Clément, le fil neuf naît hors de l'écran.
        ...Array.from({ length: 40 }, (_, n) => ({ id: 10 + n, url: `https://example.net/${n}`, titre: `Long ${n}`, fil: 2, cree_le: T + 10 + n, dernier_focus: Date.now() - 60_000 })),
      ],
      fils: [{ id: 1, nom: "Mélange", auto_nom: false, cree_le: T }, { id: 2, nom: "Long fil", auto_nom: false, cree_le: T + 5 }],
      actif: 1,
      prochain_onglet: 60,
      prochain_fil: 3,
    }),
  );
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: "ignore",
  });
  let rail = null;
  try {
    rail = await connecter((await attendreCible("surface=rail")).webSocketDebuggerUrl);
    for (let n = 0; n < 60; n++) {
      if (await rail.evaluer(`document.querySelectorAll("#fils .onglet").length === 43`).catch(() => false)) break;
      await pause(300);
    }
    const pts = await rail.evaluer(`(() => {
      const o = document.querySelector('#fils .onglet[data-onglet="3"]').getBoundingClientRect();
      const d = document.getElementById("depot");
      const z = d.getBoundingClientRect();
      return { de: { x: Math.round(o.left + 60), y: Math.round(o.top + o.height / 2) }, a: { x: Math.round(z.left + z.width / 2), y: Math.round(z.top + z.height / 2) }, visible: !d.hidden && z.height > 0 };
    })()`);
    verifier(pts.visible, "la zone « Déposer ici » est à l'écran", JSON.stringify(pts.a));
    await glisser(rail, pts.de, pts.a);
    await pause(1500);
    if (CAPTURE) {
      fs.mkdirSync(CAPTURE, { recursive: true });
      const { data } = await rail.envoyer("Page.captureScreenshot", { format: "png" });
      fs.writeFileSync(path.join(CAPTURE, "rail-depot.png"), Buffer.from(data, "base64"));
    }
    const vue = await rail.evaluer(`(() => {
      const ligne = document.querySelector('#fils .onglet[data-onglet="3"]');
      const fil = ligne && ligne.closest(".fil");
      const cadre = document.getElementById("fils").getBoundingClientRect();
      const r = ligne && ligne.getBoundingClientRect();
      return {
        fils: document.querySelectorAll("#fils .fil").length,
        filDeLOnglet: fil && fil.dataset.fil,
        tete: !!(fil && fil.querySelector(".fil-tete")),
        nom: fil && (fil.querySelector(".fil-nom") || {}).textContent,
        aLEcran: !!r && r.top >= cadre.top && r.bottom <= cadre.bottom,
      };
    })()`);
    verifier(vue.fils === 3 && vue.filDeLOnglet && vue.filDeLOnglet !== "1", "l'onglet déposé est dans un fil neuf", JSON.stringify(vue));
    verifier(vue.tete, "le fil neuf se voit comme un fil (avec son en-tête), pas comme une ligne perdue", JSON.stringify(vue));
    verifier(vue.aLEcran, "et il est à l'écran, sans avoir à défiler");
  } finally {
    try {
      rail?.ws.close();
    } catch {
      /* deja ferme */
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
