#!/usr/bin/env node
/**
 * Banc d'essai de l'ONGLET ACTIF vu par le SERVICE WORKER d'une extension (adaptateur v4,
 * `src/extensions_chrome.rs`), sur le vrai binaire, en fenêtre cachée, profil jetable, sans réseau.
 *
 * Signalé par Clément (2026-12-28) : Bitwarden ne reconnaissait pas l'onglet affiché. Son service
 * worker (menu dans les champs, Ctrl+Maj+L, enregistrement) prenait sa propre fenêtre pour l'onglet
 * actif, pendant qu'elle était ouverte et encore après sa fermeture.
 *
 * Une extension d'essai, et le vrai Bitwarden s'il est installé (son code seul, jamais ses données).
 *
 * Usage : node outils/eprouver-onglet-worker.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { createHash, generateKeyPairSync } from "node:crypto";
import { createServer } from "node:http";
import { mkdtempSync, mkdirSync, cpSync, writeFileSync, existsSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19571);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const BITWARDEN = "nngceckbapebfimnlniiiahkandclblb";
const SOURCE = join(process.env.LOCALAPPDATA || "", "Trame", "extensions-chrome", BITWARDEN);
const profil = mkdtempSync(join(tmpdir(), "trame-worker-"));
const page = (h) => `http://${h}.localhost:${PORT + 2}/`;

let echecs = 0;
const ok = (c, quoi) => { console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`); if (!c) echecs += 1; };

const cle = generateKeyPairSync("rsa", { modulusLength: 2048 }).publicKey.export({ type: "spki", format: "der" });
const ESSAI = [...createHash("sha256").update(cle).digest("hex").slice(0, 32)]
  .map((c) => String.fromCharCode(97 + parseInt(c, 16))).join("");
const d = join(profil, "extensions-chrome", ESSAI);
mkdirSync(d, { recursive: true });
writeFileSync(join(d, "manifest.json"), JSON.stringify({
  manifest_version: 3, name: "essai worker", version: "1.0", key: cle.toString("base64"),
  action: { default_popup: "popup.html" }, permissions: ["tabs"], background: { service_worker: "sw.js" },
}));
writeFileSync(join(d, "popup.html"), `<!doctype html><body style="width:300px;height:200px">essai</body>`);
writeFileSync(join(d, "sw.js"), `chrome.runtime.onInstalled.addListener(() => {});\n`);
const ids = [["extension d'essai", ESSAI]];
if (existsSync(join(SOURCE, "manifest.json"))) {
  cpSync(SOURCE, join(profil, "extensions-chrome", BITWARDEN), { recursive: true });
  ids.push(["vrai Bitwarden", BITWARDEN]);
} else console.log("(Bitwarden n'est pas installé ici : non éprouvé)");

const serveur = createServer((q, r) => { r.writeHead(200, { "Content-Type": "text/html" });
  r.end(`<!doctype html><title>${q.headers.host}</title><input type=password>`); });
await new Promise((r) => serveur.listen(PORT + 2, "127.0.0.1", r));
const enfant = spawn(BINAIRE, [], { stdio: "ignore", env: {
  ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", TRAME_NAV: page("un"),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-debugging-address=127.0.0.1`,
} });
const jusqua = async (f, ms = 15000) => {
  const fin = Date.now() + ms;
  while (Date.now() < fin) { const v = await f(); if (v) return v; await pause(150); }
  return null;
};
let barre;
const ipc = (m) => barre.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(m))}), true`);
const FORMES = {
  currentWindow: "{ active: true, currentWindow: true }",
  WINDOW_ID_CURRENT: "{ active: true, windowId: chrome.windows.WINDOW_ID_CURRENT }",
  lastFocusedWindow: "{ active: true, lastFocusedWindow: true }",
};

try {
  await attendreCible(PORT, "un.localhost");
  barre = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");
  await jusqua(() => ids.every(([, id]) => journal().includes(`Ajout de ${id} fait`)));
  await pause(2500); // Bitwarden ouvre sa page d'accueil
  await ipc({ m: "nouvelOnglet", url: page("deux") });
  await attendreCible(PORT, "deux.localhost");
  await pause(700);

  for (const [nom, id] of ids) {
    console.log(nom);
    const cible = await jusqua(async () => (await cibles(PORT)).find((t) => t.type === "service_worker" && t.url.includes(id)), 6000);
    if (!cible) { ok(false, "service worker introuvable"); continue; }
    const w = await connecter(cible.webSocketDebuggerUrl);
    const voit = async (h, quand) => {
      const vus = [];
      for (const f of Object.values(FORMES)) vus.push(await w.evaluer(`chrome.tabs.query(${f}).then((l) => l.map((t) => t.url).join())`));
      ok(vus.every((v) => v === page(h)), `${quand} : ${h}${vus.every((v) => v === page(h)) ? "" : ` (vu : ${vus.join(" ; ")})`}`);
    };
    const basculer = async () => { await ipc({ m: "chromePopup", id }); await pause(1200); };
    await ipc({ m: "activer", id: 1 }); await pause(600); await voit("un", "onglet affiché");
    await w.evaluer(`globalThis.__focus = 0, chrome.windows.onFocusChanged.addListener((f) => { if (f >= 0) globalThis.__focus += 1; }), true`);
    await basculer();
    ok((await cibles(PORT)).some((t) => t.type === "page" && t.url.includes(id)), "sa fenêtre est ouverte");
    await voit("un", "sa fenêtre ouverte");
    await w.evaluer(`globalThis.__focus = 0, true`);
    await basculer(); await voit("un", "sa fenêtre refermée");
    ok((await w.evaluer("globalThis.__focus")) > 0, "l'extension est prévenue du retour à la page");
    const fond = `fond-${id.slice(0, 4)}`;
    await w.evaluer(`chrome.tabs.create({ url: ${JSON.stringify(page(fond))}, active: false }).then(() => true)`);
    await pause(700); await voit("un", "un onglet chargé en arrière-plan");
    await basculer(); await voit("un", "arrière-plan, puis fenêtre ouverte"); await basculer();
    ok((await w.evaluer(`new Promise((r) => chrome.tabs.query({ active: true, currentWindow: true }, (l) => r(l.map((t) => t.url).join())))`)) === page("un"), "même réponse avec un rappel");
    ok(/invalid|unexpected|error/i.test(await w.evaluer(`Promise.resolve().then(() => chrome.tabs.query({ inconnu: 1 })).then(() => "", (e) => String(e))`)), "un filtre invalide reste une erreur");
    w.fermer();
  }
} catch (e) {
  ok(false, e.message);
}
barre?.fermer();
try { execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" }); } catch { /* deja parti */ }
serveur.close();
await pause(1200);
try { rmSync(profil, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 }); } catch { console.log(`      (profil gardé : ${profil})`); }
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
