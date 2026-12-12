/**
 * Éprouve les trois modes du réglage « Vidéo en plein écran » sur un vrai binaire (2026-12-12,
 * demande de Clément : « vérifie que le choix du mode plein écran fonctionne bien »).
 *
 * Pour chaque mode (fenetre, ecran, page) : le réglage est posé par le message des Réglages,
 * relu dans `reglages.json`, puis une page locale demande le plein écran (geste simulé par CDP,
 * `userGesture`), et on mesure :
 *   - l'état du moteur (`document.fullscreenElement`) et la largeur de la page ;
 *   - si le rail est caché (`document.visibilityState` de la surface rail) ;
 *   - la ligne du journal « plein ecran (mode) » ;
 * puis la sortie (Échap simulé par `exitFullscreen`) : l'interface revient, la page reprend sa largeur.
 * En dernier, un « re-plein écran » juste après une sortie (cas que traite une autre session).
 *
 * Usage : node outils/eprouver-plein-ecran-modes.mjs [--exe chemin]
 */
import { spawn } from "node:child_process";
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
const PORT = Number(process.env.TRAME_PORT_ESSAI || 9349);

let reussis = 0;
let rates = 0;
function verifier(ok, libelle, detail = "") {
  ok ? reussis++ : rates++;
  console.log(`  ${ok ? "ok  " : "RATE"} ${libelle}${detail ? ` — ${detail}` : ""}`);
}

const PAGE = `<!doctype html><meta charset="utf-8"><title>Vidéo</title>
<style>body{margin:0;background:#111;color:#eee;font:16px sans-serif} #v{width:100%;height:300px;background:#a33}</style>
<div id="v">vidéo</div>`;

async function principale() {
  const serveur = http.createServer((_, res) => {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(PAGE);
  });
  await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
  const url = `http://127.0.0.1:${serveur.address().port}/video`;
  const profil = fs.mkdtempSync(path.join(os.tmpdir(), "trame-plein-ecran-modes-"));
  fs.writeFileSync(
    path.join(profil, "session.json"),
    JSON.stringify({ onglets: [{ id: 1, url, titre: "Vidéo", fil: 1, cree_le: 1 }], fils: [{ id: 1, nom: "Vidéo", cree_le: 1 }], actif: 1, prochain_onglet: 2, prochain_fil: 2 }),
  );
  const enfant = spawn(EXE, [], {
    cwd: RACINE,
    env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
    stdio: "ignore",
  });
  const journal = () => fs.readFileSync(path.join(profil, "trame.log"), "utf8");
  const ws = [];
  try {
    const rail = await connecter((await attendreCible(PORT, "surface=rail")).webSocketDebuggerUrl);
    const page = await connecter((await attendreCible(PORT, "/video")).webSocketDebuggerUrl);
    ws.push(rail, page);
    await rail.envoyer("Runtime.enable");
    await page.envoyer("Runtime.enable");
    await pause(2000);
    const geste = (code) => page.envoyer("Runtime.evaluate", { expression: code, userGesture: true, awaitPromise: true });
    const mesurer = async () => ({
      plein: await page.evaluer(`!!document.fullscreenElement`),
      largeur: await page.evaluer(`innerWidth`),
      rail: await rail.evaluer(`document.visibilityState`),
    });
    const largeurNormale = await page.evaluer(`innerWidth`);
    console.log(`page normale : ${largeurNormale} px de large`);

    for (const mode of ["fenetre", "ecran", "page"]) {
      console.log(`\nMode « ${mode} »`);
      await rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "pleinEcran", mode }))})`);
      await pause(600);
      const reglage = JSON.parse(fs.readFileSync(path.join(profil, "reglages.json"), "utf8")).plein_ecran;
      verifier(reglage === mode, "le choix est enregistré", reglage);

      const lignesAvant = (journal().match(/plein ecran \(/g) || []).length;
      await geste(`document.getElementById("v").requestFullscreen()`);
      await pause(1500);
      const dedans = await mesurer();
      const ligne = (journal().match(/onglet \d+ : plein ecran \((\w+)\)/g) || []).slice(lignesAvant).pop() || "";
      if (mode === "page") {
        verifier(dedans.plein && dedans.rail === "visible" && dedans.largeur === largeurNormale, "la vidéo remplit la page, le rail et la barre restent", JSON.stringify(dedans));
        verifier(!ligne, "Trame ne prend pas la fenêtre", ligne || "rien au journal");
      } else {
        verifier(dedans.plein && dedans.rail === "hidden" && dedans.largeur > largeurNormale, "la vidéo prend toute la place, rail et barre cachés", JSON.stringify(dedans));
        verifier(ligne.includes(`(${mode})`), "le journal dit le bon mode", ligne || "aucune ligne");
      }

      await geste(`document.exitFullscreen()`);
      await pause(1500);
      const apres = await mesurer();
      verifier(!apres.plein && apres.rail === "visible" && apres.largeur === largeurNormale, "la sortie rend l'interface et la largeur", JSON.stringify(apres));
      await pause(1500); // laisser passer la garde de re-entrée (1,5 s)
    }

    console.log(`\nRe-plein écran juste après une sortie (mode fenetre)`);
    await rail.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "pleinEcran", mode: "fenetre" }))})`);
    await pause(500);
    await geste(`document.getElementById("v").requestFullscreen()`);
    await pause(1200);
    await geste(`document.exitFullscreen()`);
    await pause(400);
    await geste(`document.getElementById("v").requestFullscreen()`);
    await pause(3000);
    const re = await mesurer();
    verifier(re.plein && re.rail === "hidden", "un nouveau clic « plein écran » juste après la sortie est suivi (pas de vidéo coincée dans la page)", JSON.stringify(re));
    await geste(`document.exitFullscreen()`);
  } finally {
    for (const c of ws) {
      try {
        c.ws.close();
      } catch {
        /* deja ferme */
      }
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
