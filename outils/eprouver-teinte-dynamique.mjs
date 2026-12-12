/**
 * Éprouve la teinte « Dynamique » sur le vrai binaire (2026-12-12, branche teinte-dynamique-wip
 * reprise) : couleur gardée PAR ONGLET, couleur de l'icône quand la page n'annonce rien, voile
 * des fonds de la coquille.
 *
 *   1. un petit serveur local : /rouge (theme-color #e11d48), /orange (pas de theme-color, icône
 *      orange), /gris (pas de theme-color, icône grise) ;
 *   2. Trame cachée, teinte « dynamique », les trois pages en onglets ;
 *   3. on affiche chaque onglet et on lit les variables posées sur le rail : accent, --fond.
 *      Avant la reprise, l'onglet orange gardait le rouge de l'onglet d'avant.
 *
 * Usage : node outils/eprouver-teinte-dynamique.mjs [--exe chemin]
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9345);
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
// `--sites url1,url2…` : de vrais sites en onglets (en veille, comme une session restaurée) ;
// on les affiche un à un et on relève la couleur retenue pour chacun, sans verdict.
const k = args.indexOf("--sites");
const SITES = k >= 0 ? args[k + 1].split(",") : null;
// `--pause <ms>` : temps passé sur chaque site en mode `--sites` (9 s par défaut ; Clément passe
// d'un onglet à l'autre en 2 à 3 s).
const kp = args.indexOf("--pause");
const PAUSE_SITE = kp >= 0 ? Number(args[kp + 1]) : 9000;

// ------------------------------------------------------------------ une icône PNG unie, 32 px
const TABLE_CRC = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = TABLE_CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function bloc(type, donnees) {
  const t = Buffer.from(type, "ascii");
  const lg = Buffer.alloc(4);
  lg.writeUInt32BE(donnees.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([t, donnees])));
  return Buffer.concat([lg, t, donnees, crc]);
}
function pngUni([r, g, b]) {
  const cote = 32;
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(cote, 0);
  ihdr.writeUInt32BE(cote, 4);
  ihdr[8] = 8; // profondeur
  ihdr[9] = 2; // RGB
  const brut = Buffer.alloc((cote * 3 + 1) * cote);
  for (let y = 0; y < cote; y++) {
    const o = y * (cote * 3 + 1);
    brut[o] = 0;
    for (let x = 0; x < cote; x++) brut.set([r, g, b], o + 1 + x * 3);
  }
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), bloc("IHDR", ihdr), bloc("IDAT", zlib.deflateSync(brut)), bloc("IEND", Buffer.alloc(0))]);
}

const PAGES = {
  "/rouge": `<!doctype html><meta charset="utf-8"><title>Rouge</title><meta name="theme-color" content="#e11d48"><link rel="icon" href="/rouge.png"><h1>rouge</h1>`,
  "/orange": `<!doctype html><meta charset="utf-8"><title>Orange</title><link rel="icon" href="/orange.png"><h1>orange</h1>`,
  "/gris": `<!doctype html><meta charset="utf-8"><title>Gris</title><link rel="icon" href="/gris.png"><h1>gris</h1>`,
};
// La page rouge a une icône ROUGE : une icône lue au mauvais moment (avant le chargement de
// l'onglet affiché) donnait la couleur d'un autre site — piège vu chez Clément le 2026-12-12,
// que la première version du banc ne voyait pas (l'icône de la page rouge était grise).
const IMAGES = { "/orange.png": pngUni([255, 153, 0]), "/gris.png": pngUni([128, 128, 128]), "/rouge.png": pngUni([225, 29, 72]) };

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
const melanger = (a, b, t) => "#" + a.map((v, k) => Math.round(v + (b[k] - v) * t).toString(16).padStart(2, "0")).join("");
const FOND = [8, 11, 17];

async function principale() {
  const serveur = http.createServer((req, res) => {
    const chemin = req.url.split("?")[0];
    if (PAGES[chemin]) {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      return res.end(PAGES[chemin]);
    }
    if (IMAGES[chemin]) {
      res.writeHead(200, { "content-type": "image/png" });
      return res.end(IMAGES[chemin]);
    }
    res.writeHead(404);
    res.end();
  });
  await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
  const base = `http://127.0.0.1:${serveur.address().port}`;
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-teinte-"));
  const T = 1_700_000_000_000;
  fs.writeFileSync(path.join(profil, "reglages.json"), JSON.stringify({ theme: "dynamique" }));
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({
      // L'onglet gris porte un faux rouge enregistré par la 0.4.137 (sans l'adresse de l'icône) :
      // il doit être ignoré.
      onglets: (SITES || ["rouge", "orange", "gris", "orange?bis"].map((n) => `${base}/${n}`)).map((url, k) => ({ id: k + 1, url, titre: url, fil: 1, cree_le: T + k, ...(!SITES && k === 2 ? { couleur_icone: "#fe4749" } : {}) })),
      fils: [{ id: 1, nom: "Couleurs", auto_nom: false, cree_le: T }],
      actif: 1,
      prochain_onglet: 4,
      prochain_fil: 2,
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
    const lire = () => rail.evaluer(`({ accent: document.documentElement.style.getPropertyValue("--accent"), fond: document.documentElement.style.getPropertyValue("--fond") })`);
    const attendre = async (test, quoi, delai = 15000) => {
      const fin = Date.now() + delai;
      let v = null;
      while (Date.now() < fin) {
        v = await lire().catch(() => null);
        if (v && test(v)) return v;
        await pause(300);
      }
      console.log(`    (attente expirée : ${quoi} — dernier ${JSON.stringify(v)})`);
      return v;
    };
    const activer = (id) => rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "activer", id }))})`);

    if (SITES) {
      for (let n = 1; n <= SITES.length; n++) {
        await activer(n);
        await pause(PAUSE_SITE);
        const v = await lire();
        const s = JSON.parse(fs.readFileSync(path.join(profil, "session.json"), "utf8"));
        console.log(`  ${n} ${SITES[n - 1].padEnd(42)} accent ${v.accent || "(origine)"}  ·  icône retenue ${JSON.stringify(Object.fromEntries(s.onglets.filter((o) => o.couleur_icone).map((o) => [o.id, o.couleur_icone])))}`);
      }
      console.log(fs.readFileSync(path.join(profil, "trame.log"), "utf8").split("\n").filter((l) => /teinte :|favicon|icone/i.test(l)).join("\n"));
      return;
    }
    console.log("Teinte dynamique");
    let v = await attendre((x) => x.accent === "#e11d48", "rouge");
    verifier(v.accent === "#e11d48", "la page qui annonce #e11d48 donne l'accent", JSON.stringify(v));
    verifier(v.fond === melanger(FOND, [0xe1, 0x1d, 0x48], 0.1), "et voile le fond de 10 % de rouge", v.fond);

    // Réveiller l'onglet orange EN ARRIÈRE-PLAN : son icône arrive alors qu'il est caché ; le
    // moteur pourrait rendre celle de la page affichée — aucune couleur ne doit être retenue.
    await rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "reveillerFond", id: 2 }))})`);
    await pause(5000);
    const s1 = JSON.parse(fs.readFileSync(path.join(profil, "session.json"), "utf8"));
    const cache = s1.onglets.find((o) => o.id === 2);
    const v1 = await lire();
    verifier(!cache.couleur_icone && v1.accent === "#e11d48", "un onglet réveillé en arrière-plan ne prend aucune couleur, l'affiché garde la sienne", JSON.stringify({ couleur: cache.couleur_icone || null, accent: v1.accent }));

    await activer(2);
    v = await attendre((x) => x.accent === "#ff9900", "orange");
    verifier(v.accent === "#ff9900", "la page sans couleur prend celle de son icône (orange), pas le rouge d'avant", JSON.stringify(v));
    verifier(v.fond === melanger(FOND, [255, 153, 0], 0.1), "fond voilé d'orange", v.fond);

    await activer(3);
    v = await attendre((x) => x.accent === "" && x.fond === "", "gris");
    verifier(v.accent === "" && v.fond === "", "icône grise, rien d'annoncé, faux rouge enregistré ignoré : l'aspect d'origine", JSON.stringify(v));

    // Un second onglet avec la même icône (orange) : la couleur déjà confirmée sert tout de suite,
    // avant même la première lecture de sa propre icône (une seconde).
    await activer(4);
    v = await attendre((x) => x.accent === "#ff9900", "doublon orange", 6000);
    const journalDoublon = fs.readFileSync(path.join(profil, "trame.log"), "utf8");
    verifier(v.accent === "#ff9900" && !/icone de l'onglet 4 /.test(journalDoublon), "un onglet de même icône prend la couleur déjà confirmée, sans relire", JSON.stringify(v));

    await activer(1);
    v = await attendre((x) => x.accent === "#e11d48", "retour au rouge");
    verifier(v.accent === "#e11d48", "revenir sur l'onglet rouge lui rend sa couleur");

    const fichier = path.join(profil, "session.json");
    let session = null;
    const fin = Date.now() + 12000;
    while (Date.now() < fin) {
      try {
        session = JSON.parse(fs.readFileSync(fichier, "utf8"));
        if (session.onglets.find((o) => o.id === 2)?.couleur_icone) break;
      } catch {
        /* en cours d'écriture */
      }
      await pause(500);
    }
    const o2 = session && session.onglets.find((o) => o.id === 2);
    verifier(o2 && o2.couleur_icone === "#ff9900" && /orange\.png$/.test(o2.couleur_icone_source || ""), "la couleur de l'icône est gardée dans la session, avec l'adresse de son icône", o2 && `${o2.couleur_icone} ← ${o2.couleur_icone_source}`);
  } finally {
    try {
      rail?.ws.close();
    } catch {
      /* deja ferme */
    }
    spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
    serveur.close();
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
