/**
 * Éprouve l'arrêt du moteur WebView2 sur le **vrai binaire** (2026-12-27).
 *
 * Le processus principal de WebView2 a planté deux fois une seconde après la mise en veille d'un
 * onglet : Trame restait une fenêtre morte, sans rien dire. Ce banc vérifie :
 *
 *   A. moteur tué pendant l'usage → journal, session intacte, un nouveau Trame sur le même profil,
 *      l'ancien parti, les pages de retour ;
 *   B. moteur tué aussitôt à chaque démarrage → trois relances, puis Trame renonce (pas de boucle) ;
 *   C. onglet en pause fermé → sorti de pause avant destruction, et le moteur tient ;
 *   D. fermeture normale → aucune relance.
 *
 * Trame tourne cachée, sur des profils jetables. Seul le moteur DU PROFIL D'ESSAI est tué : son
 * processus est retrouvé par le dossier du profil dans sa ligne de commande.
 *
 * Usage : node outils/eprouver-moteur-arrete.mjs [--exe chemin]
 */
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));

let reussis = 0;
let rates = 0;
function verifier(ok, libelle, detail = "") {
  ok ? reussis++ : rates++;
  console.log(`  ${ok ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
  return ok;
}

const vivant = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
async function attendre(predicat, ms) {
  const fin = Date.now() + ms;
  while (Date.now() < fin) {
    if (await predicat()) return true;
    await pause(150);
  }
  return false;
}

/** Le processus principal du moteur (sans `--type=`) dont les données sont dans ce profil. */
function pidMoteur(profil) {
  const script = `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($env:PROFIL_ESSAI) -and $_.CommandLine -notmatch '--type=' } | ForEach-Object { $_.ProcessId }`;
  const sortie = execFileSync("powershell", ["-NoProfile", "-Command", script], {
    encoding: "utf8",
    env: { ...process.env, PROFIL_ESSAI: path.basename(profil) },
  });
  return sortie.split(/\s+/).filter(Boolean).map(Number);
}

function preparer(nom, port, urls) {
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), `trame-moteur-${nom}-`));
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({
      onglets: urls.map((url, n) => ({ id: n + 1, url, titre: `Page ${n + 1}`, fil: 1, cree_le: 1 })),
      fils: [{ id: 1, nom: "Essai", cree_le: 1 }],
      actif: 1,
      prochain_onglet: urls.length + 1,
      prochain_fil: 2,
    }),
  );
  const journal = () => {
    const f = path.join(profil, "trame.log");
    return fs.existsSync(f) ? fs.readFileSync(f, "utf8") : "";
  };
  return {
    profil,
    journal,
    session: () => JSON.parse(fs.readFileSync(path.join(profil, "session.json"), "utf8")),
    demarrages: () => [...journal().matchAll(/Trame demarre \(profil .*?, pid (\d+)\)/g)].map((m) => Number(m[1])),
    lancer: (env = {}) =>
      spawn(EXE, [], {
        cwd: RACINE,
        stdio: "ignore",
        env: {
          ...process.env,
          TRAME_PROFIL: profil,
          TRAME_CACHEE: "1",
          WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --remote-debugging-address=127.0.0.1`,
          ...env,
        },
      }),
    async nettoyer() {
      for (const pid of this.demarrages().filter(vivant)) {
        try {
          execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
        } catch {
          /* deja parti */
        }
      }
      await pause(1200);
      try {
        fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
      } catch (e) {
        console.warn(`(profil gardé : ${profil} — ${e.code || e.message})`);
      }
    },
  };
}

const charge = (j) => /premier chargement termine/.test(j);
/** La partie du journal écrite depuis le démarrage de ce processus. */
const depuis = (b, pid) => b.journal().split(`pid ${pid})`).slice(1).join("");

async function tuerMoteur(b) {
  let pids = [];
  await attendre(() => (pids = pidMoteur(b.profil)).length > 0, 15000);
  for (const pid of pids) process.kill(pid);
  return pids;
}

async function scenarioRelance(base) {
  console.log("A. moteur tué pendant l'usage");
  const b = preparer("a", 19611, [`${base}/un`, `${base}/deux`, `${base}/trois`]);
  try {
    const premier = b.lancer().pid;
    if (!verifier(await attendre(() => charge(b.journal()), 30000), "Trame a démarré et chargé sa page")) return;
    await pause(1500);
    const tues = await tuerMoteur(b);
    const t0 = Date.now();
    verifier(tues.length === 1, "un seul processus principal du moteur, tué", `pid ${tues}`);
    verifier(await attendre(() => /moteur WebView2 arrete/.test(b.journal()), 8000), "l'arrêt est écrit au journal");
    verifier(await attendre(() => b.demarrages().length === 2, 15000), "un nouveau Trame démarre");
    const second = b.demarrages()[1];
    verifier(await attendre(() => second && charge(depuis(b, second)), 30000), "sa page se recharge", `${Date.now() - t0} ms après l'arrêt`);
    verifier(!vivant(premier) && vivant(second), "l'ancien est parti, le nouveau vit");
    const s = b.session();
    verifier(
      s.onglets.map((o) => o.url).join() === [`${base}/un`, `${base}/deux`, `${base}/trois`].join() && s.actif === 1,
      "les trois onglets et l'onglet affiché sont intacts",
    );
    const barre = await connecter((await attendreCible(19611, "surface=barre")).webSocketDebuggerUrl);
    verifier(
      await barre.attendre("document.body.innerText.includes('Trame a redémarré')", { delai: 12000, pas: 200 }).catch(() => false),
      "la barre dit que Trame a redémarré",
    );
    barre.fermer();
    await pause(3000);
    verifier(b.demarrages().length === 2 && vivant(second), "pas de seconde relance");
  } finally {
    await b.nettoyer();
  }
}

async function scenarioRenoncement(base) {
  console.log("B. moteur tué à chaque démarrage");
  const b = preparer("b", 19612, [`${base}/un`]);
  try {
    b.lancer();
    for (let n = 1; n <= 4; n++) {
      if (!verifier(await attendre(() => b.demarrages().length === n && charge(depuis(b, b.demarrages()[n - 1])), 30000), `démarrage ${n}`)) return;
      await tuerMoteur(b);
    }
    verifier(await attendre(() => /Trame renonce/.test(b.journal()), 10000), "au 4e arrêt, Trame renonce");
    verifier(await attendre(() => !b.demarrages().some(vivant), 10000), "plus aucun Trame ne tourne");
    await pause(2500);
    verifier(b.demarrages().length === 4, "pas de cinquième démarrage", `${b.demarrages().length}`);
    verifier(b.session().onglets.length === 1, "la session est toujours là");
  } finally {
    await b.nettoyer();
  }
}

async function scenarioPause(base) {
  console.log("C. onglet en pause, puis détruit ; D. fermeture normale");
  const b = preparer("c", 19613, [`${base}/un`, `${base}/deux`, `${base}/trois`]);
  try {
    const pid = b.lancer({ TRAME_PAUSE_APRES_S: "2", TRAME_REVEILLER: "1" }).pid;
    if (!verifier(await attendre(() => /onglet 2 : en pause/.test(b.journal()) && /onglet 3 : en pause/.test(b.journal()), 45000), "les onglets 2 et 3 sont en pause")) return;
    const rail = await connecter((await attendreCible(19613, "surface=rail")).webSocketDebuggerUrl);
    const dire = (m) => rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(m))}); true`);
    await dire({ m: "endormir", id: 2 });
    verifier(await attendre(() => /onglet 2 : sorti de pause avant destruction[\s\S]*onglet 2 endormi/.test(b.journal()), 6000), "mis en veille : sorti de pause d'abord");
    await dire({ m: "fermer", id: 3 });
    verifier(await attendre(() => /onglet 3 : sorti de pause avant destruction/.test(b.journal()), 6000), "fermé : sorti de pause d'abord");
    await pause(4000);
    verifier(!/moteur WebView2 arrete/.test(b.journal()) && vivant(pid) && pidMoteur(b.profil).length === 1, "le moteur tient");
    verifier(await rail.evaluer("1 + 1") === 2, "l'interface répond");
    // Comme la croix de la fenêtre (une fenêtre cachée ignore `taskkill` sans /F).
    await dire({ m: "fenetre", action: "fermer" });
    rail.fermer();
    verifier(await attendre(() => !vivant(pid), 10000), "Trame se ferme");
    await pause(3000);
    verifier(b.demarrages().length === 1 && !/moteur WebView2 arrete/.test(b.journal()), "fermeture normale : aucune relance");
  } finally {
    await b.nettoyer();
  }
}

const serveur = http.createServer((q, r) => {
  r.setHeader("Content-Type", "text/html; charset=utf-8");
  r.end(`<!doctype html><title>Page ${q.url}</title><p>Page ${q.url}</p>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${serveur.address().port}`;
try {
  // Profils, ports et processus séparés : les trois scénarios tournent ensemble.
  await Promise.all([scenarioRelance(base), scenarioRenoncement(base), scenarioPause(base)]);
} catch (e) {
  rates++;
  console.error(`ECHEC : ${e.message}`);
}
serveur.close();
console.log(`\n${reussis}/${reussis + rates} vérifications`);
process.exit(rates ? 1 : 0);
