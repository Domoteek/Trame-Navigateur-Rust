#!/usr/bin/env node
/**
 * Banc d'essai de « Recharger sans le cache » (Ctrl+F5, Ctrl+Maj+R, menu de la page), sur le vrai
 * binaire, en fenêtre cachée (ne vole pas le focus), sans réseau.
 *
 * Demande de Clément (2026-12-22) : des badges redessinés sous le même nom restaient les anciens.
 * Un site local sert une image gardable un jour et compte les demandes : le rechargement simple
 * ne doit pas la redemander, le rechargement sans cache doit la redemander.
 *
 * Usage : node outils/eprouver-sans-cache.mjs   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19511);
const PORT_HTTP = 19513;
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-sans-cache-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

let pages = 0;
let images = 0;
const serveur = createServer((req, res) => {
  if (req.url.startsWith("/badge.svg")) {
    images += 1;
    res.writeHead(200, { "Content-Type": "image/svg+xml", "Cache-Control": "public, max-age=86400" });
    res.end(`<svg xmlns="http://www.w3.org/2000/svg" width="${images * 10}" height="10"/>`);
  } else if (req.url === "/") {
    pages += 1;
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-cache" });
    res.end(`<!doctype html><title>essai</title><img src="/badge.svg">`);
  } else {
    res.writeHead(404).end();
  }
});
await new Promise((r) => serveur.listen(PORT_HTTP, "127.0.0.1", r));

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: `http://essai.localhost:${PORT_HTTP}/`,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

try {
  const page = await connecter((await attendreCible(PORT_CDP, "essai.localhost")).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 15000 });
  await pause(1500);
  const barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);

  /** Lance `geste`, attend que la page soit redemandée, rend le nombre de demandes de l'image. */
  const recharger = async (geste) => {
    const avantPages = pages;
    const avantImages = images;
    await geste();
    const fin = Date.now() + 10000;
    while (pages === avantPages && Date.now() < fin) await pause(100);
    await pause(1500);
    return { page: pages - avantPages, image: images - avantImages };
  };
  const message = (m) => () => barre.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "${m}" })), true`);
  const touche = (key, code, vk, modifiers) => async () => {
    await page.envoyer("Input.dispatchKeyEvent", { type: "rawKeyDown", key, code, windowsVirtualKeyCode: vk, modifiers });
    await page.envoyer("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: vk, modifiers });
  };

  const simple = await recharger(message("recharger"));
  ok(simple.page === 1 && simple.image === 0, `rechargement simple : page redemandée, image gardée (${JSON.stringify(simple)})`);
  for (const [nom, geste] of [
    ["menu", message("rechargerSansCache")],
    ["Ctrl+F5", touche("F5", "F5", 116, 2)],
    ["Ctrl+Maj+R", touche("R", "KeyR", 82, 10)],
  ]) {
    const r = await recharger(geste);
    ok(r.page === 1 && r.image === 1, `${nom} : page et image retéléchargées une fois (${JSON.stringify(r)})`);
  }
  const largeur = await page.evaluer(`document.querySelector("img").naturalWidth`);
  ok(largeur === images * 10, `la nouvelle image est affichée (${largeur} px)`);
  barre.fermer();
  page.fermer();
} catch (e) {
  ok(false, e.message);
}

try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  /* deja parti */
}
serveur.close();
await pause(1500);
try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
