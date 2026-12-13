#!/usr/bin/env node
/**
 * Banc d'essai du PANNEAU D'EXTENSION (popup dans le panneau de droite), sur le vrai binaire,
 * en fenetre cachee (ne vole pas le focus).
 *
 * Symptome signale par Clement le 2026-12-03 : « Impossible d'ouvrir l'interface de l'extension »
 * par intermittence sur Bitwarden. Journal du poste : la MEME webview de panneau ouvre la popup a
 * 19:29:36, puis refuse toute navigation a partir de 19:30:24 avec
 * `ERROR_INVALID_STATE (0x8007139F)` — et ne s'en remet pas jusqu'au redemarrage.
 *
 * Ce banc mesure une cause candidate : la page de la popup appelle `window.close()` (Bitwarden le
 * fait, mesure dans popup/main.js), et WebView2 ferme alors la webview du panneau ; Trame continue
 * de naviguer dedans et le moteur refuse.
 *
 * Usage : node outils/eprouver-panneau-extension.mjs [--scenario fermeture|delai]
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, cpSync, existsSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const ID = "nngceckbapebfimnlniiiahkandclblb"; // Bitwarden
const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19497);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const SOURCE = process.env.TRAME_EXT_SOURCE || join(process.env.LOCALAPPDATA, "Trame", "extensions-chrome", ID);
const PAGE = process.env.TRAME_NAV || "https://example.com/";
const scenario = process.argv.includes("--scenario")
  ? process.argv[process.argv.indexOf("--scenario") + 1]
  : "fermeture";

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

const profil = mkdtempSync(join(tmpdir(), "trame-panneau-ext-"));
cpSync(SOURCE, join(profil, "extensions-chrome", ID), { recursive: true });

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: PAGE,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

const journal = () =>
  existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "";
const compte = (motif) => journal().split("\n").filter((l) => motif.test(l)).length;

/** Envoie un message depuis la barre, comme le ferait l'interface. */
async function ipc(message) {
  const barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(message))}), true`);
  barre.fermer();
}

/** La cible CDP du panneau (la popup de l'extension). */
async function ciblePanneau(delai = 15000) {
  const fin = Date.now() + delai;
  while (Date.now() < fin) {
    const c = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes(ID));
    if (c) return c;
    await pause(300);
  }
  return null;
}

try {
  await attendreCible(PORT_CDP, "example.com");
  await pause(6000); // le moteur charge l'extension deposee a la main

  // 1. le panneau s'ouvre une premiere fois
  await ipc({ m: "chromePopup", id: ID });
  const premier = await ciblePanneau();
  ok(!!premier, "le panneau ouvre la popup (1re ouverture)");
  ok(compte(/panneau droit : popup de l'extension/) === 1, "journal : popup ouverte");

  // 1 bis. Un menu et le panneau se disputent le meme coin (2026-12-13) : ouvrir le menu d'un
  // onglet doit fermer le panneau, sinon les deux popups se superposent en decalage.
  const fermesAvantMenu = compte(/panneau droit ferme/);
  await ipc({ m: "menuPage", id: 1, y: 200 });
  await pause(900);
  ok(
    compte(/panneau droit ferme/) === fermesAvantMenu + 1,
    "le menu d'un onglet ferme le panneau d'extension"
  );

  // 2. ce qui se passe pendant que le panneau est ouvert, selon le scenario
  if (scenario === "fermeture") {
    // La page de la popup se ferme elle-meme, comme le fait Bitwarden (`window.close()`).
    if (premier) {
      const c = await connecter(premier.webSocketDebuggerUrl);
      await c.evaluer("window.close(), true").catch(() => {});
      c.fermer();
      console.log("      window.close() envoye a la page du panneau");
      await pause(1500);
    }
  } else if (scenario === "mort") {
    // Le panneau est tue de l'exterieur (comme le faisait `window.close()` avant le garde-fou) :
    // on obtient exactement l'etat qui rendait la webview inutilisable.
    if (premier) {
      const r = await fetch(`http://127.0.0.1:${PORT_CDP}/json/close/${premier.id}`);
      console.log(`      panneau tue par CDP (/json/close : ${r.status})`);
      await pause(1500);
    }
  } else {
    console.log("      panneau laisse ouvert 20 s, sans rien faire");
    await pause(20000);
  }

  // 3. on ferme le panneau comme le fait l'interface : le meme message le referme.
  const fermes = compte(/panneau droit ferme/);
  await ipc({ m: "chromePopup", id: ID });
  await pause(1200);
  ok(compte(/panneau droit ferme/) === fermes + 1, "le panneau se referme (bascule)");

  // 4. on le rouvre
  await ipc({ m: "chromePopup", id: ID });
  await pause(4000);
  const refus = compte(/popup d[' ]extension : WebView2/);
  const ouvertes = compte(/panneau droit : popup de l'extension/);
  console.log(`      journal : ${ouvertes} ouverture(s), ${refus} refus`);
  console.log(`      processus vivant : ${enfant.exitCode === null ? "oui" : `non (code ${enfant.exitCode})`}`);
  const t = await cibles(PORT_CDP);
  console.log(`      cibles CDP : ${t.map((c) => `${c.type}:${c.url.slice(0, 60)}`).join(" | ") || "aucune"}`);
  console.log("      journal (10 dernieres lignes) :");
  for (const l of journal().split("\n").filter(Boolean).slice(-10)) console.log(`        ${l}`);
  ok(refus === 0, "le moteur ne refuse pas la navigation");
  ok(ouvertes >= 2, "le panneau se rouvre (2e ouverture)");
  ok(!/Impossible d'ouvrir l'interface de l'extension/.test(journal()), "aucun toast d'echec");
  if (scenario === "mort") {
    ok(/panneau droit : panneau recree/.test(journal()), "le panneau mort a ete recree (journal)");
  }
} catch (e) {
  ok(false, e.message);
}

for (const l of journal().split("\n").filter((l) => /panneau droit|popup d.extension|toast/i.test(l)).slice(-10)) {
  console.log(`      ${l.trim()}`);
}

try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  /* deja parti */
}
await pause(1500);
try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil garde : ${profil})`);
}
console.log(echecs ? `\n${echecs} echec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
