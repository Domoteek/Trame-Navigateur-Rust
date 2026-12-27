/**
 * Éprouve l'historique (Ctrl+H) sur le **vrai binaire** (2026-12-27).
 *
 *   1. une page qui change d'adresse sans recharger (la vidéo suivante de YouTube) est notée ;
 *   2. un titre posé après le chargement corrige la visite, sans en ajouter une ;
 *   3. Ctrl+H ouvre la page, avec les visites ; un clic ouvre un onglet ;
 *   4. retirer une page l'enlève aussi du fichier ; un site ne peut ni lire ni vider l'historique.
 *
 * Trame cachée, profil jetable, serveur local. Usage : node outils/eprouver-historique.mjs [--exe chemin]
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { attendreCible, cibles, connecter, pause, raccourciClavier } from "./cdp.mjs";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const PORT = 19631;

let reussis = 0;
let rates = 0;
function verifier(ok, libelle, detail = "") {
  ok ? reussis++ : rates++;
  console.log(`  ${ok ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}

const serveur = http.createServer((q, r) => {
  r.setHeader("Content-Type", "text/html; charset=utf-8");
  // « /tardive » : le vrai titre n'arrive qu'une seconde après la fin du chargement.
  const script = q.url === "/tardive" ? `<script>setTimeout(() => (document.title = "Titre final"), 1000)</script>` : "";
  r.end(`<!doctype html><title>${q.url === "/tardive" ? "Provisoire" : `Page ${q.url}`}</title><p>${q.url}</p>${script}`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${serveur.address().port}`;

const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-historique-"));
fs.writeFileSync(
  path.join(profil, "session.json"),
  JSON.stringify({
    onglets: [{ id: 1, url: `${base}/tardive`, titre: "Ancien titre", fil: 1, cree_le: 1 }],
    fils: [{ id: 1, nom: "Essai", cree_le: 1 }],
    actif: 1,
    prochain_onglet: 2,
    prochain_fil: 2,
  }),
);
const fichier = path.join(profil, "history.jsonl");
/** Comme Trame à la relecture : même date et même adresse, la dernière ligne l'emporte. */
function relire() {
  const vues = new Map();
  if (fs.existsSync(fichier)) {
    for (const l of fs.readFileSync(fichier, "utf8").split("\n").filter(Boolean)) {
      const e = JSON.parse(l);
      vues.set(`${e.ts} ${e.url}`, e);
    }
  }
  return [...vues.values()];
}
async function attendre(predicat, ms = 8000) {
  const fin = Date.now() + ms;
  while (Date.now() < fin) {
    if (await predicat()) return true;
    await pause(150);
  }
  return false;
}
const titres = (suffixe) => relire().filter((e) => e.url === base + suffixe).map((e) => e.titre);

const enfant = spawn(EXE, [], {
  cwd: RACINE,
  stdio: "ignore",
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-debugging-address=127.0.0.1`,
  },
});
try {
  const site = await connecter((await attendreCible(PORT, `${base}/tardive`)).webSocketDebuggerUrl);
  verifier(await attendre(() => titres("/tardive").join() === "Titre final"), "titre tardif : la visite est corrigée, une seule fois", titres("/tardive").join(" | "));

  await site.evaluer(`history.pushState({}, "", "/video-2"); document.title = "Vidéo 2"; true`);
  verifier(await attendre(() => titres("/video-2").join() === "Vidéo 2"), "adresse changée sans recharger : notée avec son titre", titres("/video-2").join(" | "));

  await site.evaluer(`location.href = "/autre"; true`);
  verifier(await attendre(() => titres("/autre").length === 1), "chargement ordinaire : noté");
  await pause(1500);
  verifier(titres("/autre").join() === "Page /autre", "une seule fois, avec le bon titre", titres("/autre").join(" | "));

  // Un site qui essaie : refusé, sans réponse.
  await site.evaluer(`window.trame = { historique: () => (window.vole = true) }; for (const m of ["historiqueListe", "historiqueVider"]) window.ipc && window.ipc.postMessage(JSON.stringify({ m })); true`);
  await pause(800);
  verifier(!(await site.evaluer("!!window.vole")) && relire().length === 3, "un site ne lit pas l'historique et ne le vide pas");

  await raccourciClavier(site, "historique");
  const h = await connecter((await attendreCible(PORT, "historique.html")).webSocketDebuggerUrl);
  verifier(await h.attendre("document.querySelectorAll('.visite').length === 3", { delai: 10000, pas: 200 }).catch(() => false), "Ctrl+H ouvre la page, avec les 3 visites");
  verifier((await h.evaluer("[...document.querySelectorAll('.titre')].map((n) => n.textContent).join('|')")) === "Page /autre|Vidéo 2|Titre final", "la plus récente d'abord");

  await h.evaluer(`[...document.querySelectorAll('.visite')].find((n) => n.textContent.includes('Vidéo 2')).querySelector('.retirer').click(); true`);
  verifier(await attendre(() => titres("/video-2").length === 0 && relire().length === 2), "retirée du fichier");
  verifier(await h.attendre("document.querySelectorAll('.visite').length === 2", { delai: 5000, pas: 200 }).catch(() => false), "et de la page");

  await h.evaluer(`document.querySelector('.visite .titre').click(); true`);
  verifier(await attendre(async () => (await cibles(PORT)).filter((c) => c.type === "page" && c.url === `${base}/autre`).length === 2), "un clic ouvre la page dans un nouvel onglet");
  verifier((await cibles(PORT)).some((c) => c.url.includes("historique.html")), "la page Historique reste ouverte");
  h.fermer();
  site.fermer();
} catch (e) {
  rates++;
  console.error(`ECHEC : ${e.message}`);
} finally {
  spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
  await pause(1500);
  try {
    fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
  } catch (e) {
    console.warn(`(profil gardé : ${profil} — ${e.code || e.message})`);
  }
  serveur.close();
}
console.log(`\n${reussis}/${reussis + rates} vérifications`);
process.exit(rates ? 1 : 0);
