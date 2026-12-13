#!/usr/bin/env node
/**
 * Banc d'essai des FENÊTRES AUTORISÉES (2026-12-13, « joko marche pas »).
 *
 * Une fenêtre demandée depuis une page est bloquée quand elle vise un autre site que l'onglet :
 * c'est la protection anti-popunder. Une extension (Joko) qui ouvre sa fenêtre depuis la page est
 * indistinguable d'une pub — WebView2 ne donne pas l'origine de la demande. Le toast propose donc
 * deux gestes : « Ouvrir à côté » et « Toujours autoriser ». Ce banc vérifie :
 *
 *   1. la demande est bloquée (toast, deux boutons) ;
 *   2. « Toujours autoriser » retient le domaine dans `reglages.json` ;
 *   3. une SECONDE fenêtre vers ce domaine passe, sans repasser par le blocage.
 *
 * Déterministe : la demande vient d'un `window.open` injecté dans la page, pas du hasard d'un site.
 * Réseau : example.com pour l'onglet, joko.com comme domaine bloqué puis autorisé (aucune connexion
 * à joko.com n'est nécessaire — la fenêtre accordée reste interne).
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19499);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-fenetre-autorisee-"));

let echecs = 0;
const ok = (condition, quoi) => {
  console.log(`  ${condition ? "ok  " : "ECHEC"} ${quoi}`);
  if (!condition) echecs += 1;
};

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
const journal = () => (readFileSync(join(profil, "trame.log"), "utf8") || "").split("\n");
const compte = (motif) => journal().filter((l) => motif.test(l)).length;

try {
  await attendreCible(PORT, "example.com");
  await pause(4000);
  const page = (await cibles(PORT)).find((t) => t.type === "page" && t.url.includes("example.com"));
  const pg = await connecter(page.webSocketDebuggerUrl);
  await pg.envoyer("Runtime.enable");
  await pg.evaluer(`window.open("https://joko.com/depuis-la-page", "_blank"); true`);
  await pause(2000);

  // 1. la demande est bloquée, et le toast offre les deux gestes
  ok(compte(/fenêtre surgissante vers un autre site bloquée : joko\.com/) >= 1, "la fenêtre vers un autre site est bloquée");
  let b = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  await b.envoyer("Runtime.enable");
  const toast = await b.evaluer(`(() => {
    const t = document.getElementById("toast");
    return t ? { texte: t.textContent.trim(), boutons: [...t.querySelectorAll(".toast-action")].map((x) => x.textContent) } : null;
  })()`);
  ok(!!toast && /bloquée/.test(toast.texte), `le toast annonce le blocage (${toast && toast.texte})`);
  ok(!!toast && toast.boutons.length === 2, `deux gestes proposés (${toast && toast.boutons.join(" | ")})`);

  // 2. « Toujours autoriser » retient le domaine
  const fermes = compte(/fenêtre surgissante vers un autre site bloquée/);
  await b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "fenetreAutoriser" }))}), true`);
  await pause(2500);
  const reglages = JSON.parse(readFileSync(join(profil, "reglages.json"), "utf8"));
  ok(
    (reglages.fenetres_autorisees || []).includes("joko.com"),
    `joko.com est retenu (${JSON.stringify(reglages.fenetres_autorisees)})`
  );

  // 3. une seconde fenêtre vers ce domaine passe
  await pg.evaluer(`window.open("https://joko.com/encore", "_blank"); true`);
  await pause(2500);
  ok(
    compte(/fenetre autorisee pour ce site -> accordee : joko\.com/) >= 1,
    "la seconde fenêtre est accordée (journal)"
  );
  ok(
    compte(/fenêtre surgissante vers un autre site bloquée/) === fermes,
    "elle n'est plus bloquée"
  );
  // 4. on peut la retirer (Réglages → Confidentialité), et le blocage revient
  await b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "fenetreOublier", domaine: "joko.com" }))}), true`);
  await pause(2000);
  const apres = JSON.parse(readFileSync(join(profil, "reglages.json"), "utf8"));
  ok(!(apres.fenetres_autorisees || []).includes("joko.com"), `le retrait est enregistré (${JSON.stringify(apres.fenetres_autorisees)})`);
  const avant = compte(/fenêtre surgissante vers un autre site bloquée/);
  await pg.evaluer(`window.open("https://joko.com/troisieme", "_blank"); true`);
  await pause(2500);
  ok(compte(/fenêtre surgissante vers un autre site bloquée/) > avant, "après le retrait, la fenêtre est de nouveau bloquée");
  await pg.fermer();
  b.fermer();
} catch (e) {
  ok(false, e.message);
} finally {
  try {
    execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
  } catch {
    /* déjà parti */
  }
  await pause(800);
  try {
    rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
  } catch {
    /* Windows reprendra */
  }
}

console.log(echecs === 0 ? "\nFenêtres autorisées : elles passent, une fois le site autorisé." : `\n${echecs} vérification(s) en échec.`);
process.exitCode = echecs === 0 ? 0 : 1;
