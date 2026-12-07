#!/usr/bin/env node
/**
 * Banc d'essai : une extension Chrome « toutes les pages » ne doit jamais tourner dans les pages
 * de Trame (barre, rail, Réglages), mais toujours sur les sites. Vrai binaire, Trame cachée.
 *
 * Constat du 2026-12-07 : AdBlock, installé chez un fils de Clément, s'injectait dans la barre, le
 * rail et les Réglages (servis en `http://trame.localhost`) ; le gestionnaire d'extensions était
 * devenu inutilisable. Trame ajoute désormais `http(s)://trame.localhost/*` aux `exclude_matches`
 * des scripts de contenu (`extensions_chrome::exclure_pages_trame`), à l'installation et à chaque
 * démarrage (extensions déjà installées comprises).
 *
 * Déroulé : profil neuf où l'extension d'essai est DÉJÀ posée sans exclusion (comme une extension
 * installée par une version d'avant), démarrage, puis lecture des mondes isolés de chaque cible.
 *
 * Usage : node outils/eprouver-extensions-hors-trame.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI ;
 *         le dossier ui/ doit être à côté du binaire ; réseau requis pour example.com)
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { cibles, connecter, attendreCible, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19653);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-ext-hors-trame-"));
const NOM = "Essai partout";
const ID = "aaaabbbbccccddddeeeeffffgggghhhh";
const ext = join(profil, "extensions-chrome", ID);
mkdirSync(ext, { recursive: true });
writeFileSync(
  join(ext, "manifest.json"),
  JSON.stringify({ manifest_version: 3, name: NOM, version: "1.0", content_scripts: [{ matches: ["<all_urls>"], js: ["cs.js"], run_at: "document_start" }] }),
);
writeFileSync(join(ext, "cs.js"), "document.documentElement.dataset.essaiPartout = '1';\n");
writeFileSync(join(profil, "reglages.json"), JSON.stringify({ anti_pistage: "equilibree", pistage_revu: true }));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

/** Les mondes isolés (extensions) présents dans une cible. */
async function mondes(t) {
  const p = await connecter(t.webSocketDebuggerUrl);
  const noms = new Set();
  p.ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    if (m.method === "Runtime.executionContextCreated" && m.params.context.auxData?.type === "isolated") noms.add(m.params.context.name);
  });
  await p.envoyer("Runtime.enable");
  await pause(800);
  p.fermer();
  return [...noms];
}

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: "https://example.com/",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

try {
  await attendreCible(PORT, "example.com");
  await pause(8000);
  const manifeste = JSON.parse(readFileSync(join(ext, "manifest.json"), "utf8"));
  ok(manifeste.content_scripts[0].exclude_matches?.includes("http://trame.localhost/*"), "manifeste retouché au démarrage (pages de Trame exclues)");
  const log = readFileSync(join(profil, "trame.log"), "utf8");
  ok(new RegExp(`${NOM} \\(active\\)`).test(log), "l'extension d'essai est chargée et active");
  const toutes = (await cibles(PORT)).filter((t) => t.type === "page");
  for (const t of toutes) {
    const m = await mondes(t);
    const trame = t.url.includes("trame.localhost");
    console.log(`      ${t.url.slice(0, 55).padEnd(55)} mondes : ${JSON.stringify(m)}`);
    if (trame) ok(!m.includes(NOM), `pas d'extension dans ${new URL(t.url).pathname}${new URL(t.url).search}`);
    else ok(m.includes(NOM), `l'extension tourne toujours sur ${new URL(t.url).host}`);
  }
} catch (e) {
  ok(false, e.message);
}

try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  /* deja parti */
}
await pause(2500);
try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
