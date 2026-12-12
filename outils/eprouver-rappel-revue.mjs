/**
 * Éprouve le rappel hebdomadaire de la revue (plan n°2, point 7) dans la **vraie application** :
 *
 *   1. Trame d'essai cachée, profil jetable : un onglet vu il y a 10 jours, un il y a 4 jours,
 *      l'actif à l'instant ;
 *   2. pendant la première minute, aucun rappel ;
 *   3. passé la minute : « 1 onglet pas ouvert depuis une semaine. » en bas du rail, bouton Revue ;
 *   4. le bouton ouvre le volet de la revue et le message part ;
 *   5. la date du rappel est retenue (le silence de sept jours se lit dans le code).
 *
 * Usage : node outils/eprouver-rappel-revue.mjs [--exe chemin]   (~1 min 20)
 */
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { attendreCible, connecter, pause } from "./cdp.mjs";

const RACINE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const i = args.indexOf("--exe");
const EXE = path.resolve(RACINE, i >= 0 && args[i + 1] ? args[i + 1] : process.env.TRAME_BINAIRE || path.join("target", "release", "trame.exe"));
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9353);

const T = 1_700_000_000_000;
const MAINTENANT = Date.now();
const JOUR = 86400_000;
const VUS = { 1: MAINTENANT - 10 * JOUR, 2: MAINTENANT - 4 * JOUR, 3: MAINTENANT - 1000 };
const onglet = (id, url, titre) => ({ id, url, titre, fil: 1, cree_le: T + id, dernier_focus: VUS[id] });
const SESSION = {
  onglets: [
    onglet(1, "https://example.com/oublie", "Oublié"),
    onglet(2, "https://example.com/recent", "Récent"),
    onglet(3, "trame://localhost/reglages.html", "Réglages"),
  ],
  fils: [{ id: 1, nom: "Essai", auto_nom: false, cree_le: T }],
  actif: 3,
  prochain_onglet: 4,
  prochain_fil: 2,
};

let reussis = 0;
let rates = 0;
function verifier(condition, libelle, detail = "") {
  if (condition) reussis++;
  else rates++;
  console.log(`  ${condition ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}

const ZONE = `(() => { const z = document.getElementById("ranger-defaire"); return { visible: !z.hidden, texte: document.getElementById("ranger-defaire-txt").textContent, bouton: document.getElementById("ranger-defaire-btn").textContent }; })()`;

async function principale() {
  if (!fs.existsSync(EXE)) {
    console.error(`Binaire absent : ${EXE}`);
    process.exit(2);
  }
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-rappel-"));
  fs.writeFileSync(path.join(profil, "session.json"), JSON.stringify(SESSION, null, 2), "utf8");
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: "ignore",
  });
  let cdp = null;
  try {
    cdp = await connecter((await attendreCible(PORT, "surface=rail")).webSocketDebuggerUrl);
    await cdp.envoyer("Runtime.enable");
    await cdp.attendre(`document.querySelectorAll("#fils .onglet").length === 3`, { delai: 30000, quoi: "les trois onglets du rail" });
    console.log("Rappel de la revue");
    await pause(5000);
    const tot = await cdp.evaluer(ZONE);
    verifier(!tot.visible, "aucun rappel pendant la première minute", JSON.stringify(tot));

    await cdp.attendre(`!document.getElementById("ranger-defaire").hidden`, { delai: 90000, quoi: "le rappel après la première minute" });
    const z = await cdp.evaluer(ZONE);
    verifier(z.texte === "1 onglet pas ouvert depuis une semaine.", "le rappel compte l'onglet vu il y a 10 jours, pas celui de 4 jours", z.texte);
    verifier(z.bouton === "Revue", "le bouton s'appelle Revue", z.bouton);
    const retenu = await cdp.evaluer(`Number(localStorage.getItem("trame.revue.rappel")) || 0`);
    verifier(Math.abs(retenu - Date.now()) < 120000, "la date du rappel est retenue");

    await cdp.evaluer(`document.getElementById("ranger-defaire-btn").click()`);
    await pause(400);
    const apres = await cdp.evaluer(`({ volet: !document.getElementById("volet").hidden, titre: (document.querySelector("#volet h2, #volet .volet-titre, #volet-titre") || {}).textContent || "", zone: !document.getElementById("ranger-defaire").hidden, bouton: document.getElementById("ranger-defaire-btn").textContent, oublie: !!document.querySelector("#volet [data-onglet='1'], #volet .revue-groupe") })`);
    verifier(apres.volet && apres.oublie, "le bouton ouvre la revue, avec l'onglet oublié", JSON.stringify(apres));
    verifier(!apres.zone && apres.bouton === "Défaire", "le message part et le bouton reprend son nom");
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
