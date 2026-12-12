/**
 * Éprouve la capture des icônes d'accès rapides sur le vrai binaire et de VRAIS sites
 * (2026-12-12) : WebView2 rend d'abord une image générique (590 octets en data URL, la même pour
 * tous les sites) ; l'icône gardée doit être la vraie (confirmée par deux lectures identiques).
 *
 * Trame cachée, profil jetable, accès rapides YouTube et viainvest sans icône ; on affiche
 * chaque site, puis on relit `acces.json`.
 *
 * Usage : node outils/eprouver-icones-acces.mjs [--exe chemin]   (réseau nécessaire)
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
const EXE = path.resolve(RACINE, i >= 0 ? args[i + 1] : path.join("target", "release", "trame.exe"));
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9355);
const SITES = [
  ["https://www.youtube.com/", "YouTube"],
  ["https://dashboard.viainvest.com/en/login", "viainvest"],
];

async function principale() {
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-icones-acces-"));
  const T = 1_700_000_000_000;
  fs.writeFileSync(path.join(profil, "acces.json"), JSON.stringify(SITES.map(([url, titre]) => ({ url: new URL(url).origin + "/", titre, ajoute_le: T, rail: true }))));
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({ onglets: SITES.map(([url, titre], k) => ({ id: k + 1, url, titre, fil: 1, cree_le: T + k })), fils: [{ id: 1, nom: "Icônes", cree_le: T }], actif: 1, prochain_onglet: 9, prochain_fil: 2 }),
  );
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: "ignore",
  });
  let ok = true;
  try {
    const rail = await connecter((await attendreCible(PORT, "surface=rail")).webSocketDebuggerUrl);
    for (let k = 1; k <= SITES.length; k++) {
      await rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "activer", id: k }))})`);
      await pause(9000);
    }
    rail.ws.close();
    const acces = JSON.parse(fs.readFileSync(path.join(profil, "acces.json"), "utf8"));
    const tailles = new Set();
    for (const a of acces) {
      const n = (a.icone || "").length;
      tailles.add(n);
      const bon = a.icone && a.icone.startsWith("data:") && n !== 590;
      if (!bon) ok = false;
      console.log(`  ${bon ? "ok  " : "RATE"} ${a.titre} : ${a.icone ? (a.icone.startsWith("data:") ? `image de ${n} car.` : "adresse") : "pas d'icône"}`);
    }
    const distinctes = tailles.size === acces.length;
    if (!distinctes) ok = false;
    console.log(`  ${distinctes ? "ok  " : "RATE"} une image différente par site (pas la même image générique)`);
  } finally {
    spawn("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
    await pause(1500);
    try {
      fs.rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
    } catch {
      /* le ménage de Windows reprendra le dossier */
    }
  }
  console.log(ok ? "\nicônes des accès : bonnes" : "\nicônes des accès : FAUSSES");
  return ok;
}

principale()
  .then((ok) => process.exit(ok ? 0 : 1))
  .catch((e) => {
    console.error(`ECHEC : ${e.message}`);
    process.exit(1);
  });
