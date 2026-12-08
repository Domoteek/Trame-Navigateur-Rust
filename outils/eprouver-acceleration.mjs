#!/usr/bin/env node
/**
 * Banc d'essai du réglage « Accélération matérielle » (Réglages → Général → Dépannage), sur le
 * vrai binaire, en Trame caché (TRAME_CACHEE=1 : ne vole pas le focus).
 *
 * Lance Trame deux fois sur un profil jetable :
 *   1. réglage allumé (défaut)  → WebGL rend par la vraie carte graphique ;
 *   2. réglage coupé            → le moteur dessine sans carte graphique (WebGL logiciel
 *      SwiftShader, ou pas de WebGL du tout), et le journal le dit.
 *
 * Usage : node outils/eprouver-acceleration.mjs   (TRAME_BINAIRE pour un autre exe)
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, readFileSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { cibles, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19497);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

const RENDU = `(() => {
  const c = document.createElement("canvas");
  const gl = c.getContext("webgl");
  if (!gl) return "sans webgl";
  const ext = gl.getExtension("WEBGL_debug_renderer_info");
  return ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
})()`;

async function lancer(acceleration) {
  const profil = mkdtempSync(join(tmpdir(), "trame-accel-"));
  writeFileSync(
    join(profil, "reglages.json"),
    JSON.stringify({ acceleration_materielle: acceleration, astuces: false }),
    "utf8",
  );
  const enfant = spawn(BINAIRE, ["https://example.com"], {
    env: {
      ...process.env,
      TRAME_PROFIL: profil,
      TRAME_CACHEE: "1",
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    },
    stdio: "ignore",
  });
  try {
    let page = null;
    for (let i = 0; i < 120 && !page; i++) {
      page = (await cibles(PORT)).find((t) => t.type === "page" && t.url.startsWith("https://example.com"));
      if (!page) await pause(500);
    }
    if (!page) throw new Error("aucune page example.com");
    const cdp = await connecter(page.webSocketDebuggerUrl);
    await cdp.attendre("document.readyState === 'complete'");
    const rendu = String(await cdp.evaluer(RENDU));
    cdp.fermer();
    await pause(500);
    const log = join(profil, "trame.log");
    const journal = existsSync(log) ? readFileSync(log, "utf8") : "";
    return { rendu, journal };
  } finally {
    try {
      execFileSync("taskkill", ["/F", "/T", "/PID", String(enfant.pid)], { stdio: "ignore" });
    } catch {
      /* deja parti */
    }
    await pause(1500);
    try {
      rmSync(profil, { recursive: true, force: true });
    } catch {
      /* moteur encore en train de lacher le profil */
    }
  }
}

const logiciel = (r) => r === "sans webgl" || /swiftshader|software|basic render/i.test(r);

console.log("accélération allumée :");
const avec = await lancer(true);
console.log(`       rendu WebGL = ${avec.rendu}`);
ok(!logiciel(avec.rendu), "la page dessine par la carte graphique");
ok(!avec.journal.includes("accélération matérielle coupée"), "le journal ne parle pas de coupure");

console.log("accélération coupée :");
const sans = await lancer(false);
console.log(`       rendu WebGL = ${sans.rendu}`);
ok(logiciel(sans.rendu), "la page dessine sans la carte graphique");
ok(sans.journal.includes("accélération matérielle coupée"), "le journal le dit");

console.log(echecs ? `\n${echecs} échec(s)` : "\ntout passe");
process.exit(echecs ? 1 : 0);
