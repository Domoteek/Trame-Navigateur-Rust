#!/usr/bin/env node
/**
 * Sonde : sélectionner l'adresse dans la Couture sur un site donné (bug vu par Clément sur GitHub,
 * 2026-12-01 : impossible de sélectionner l'URL). Trame caché, profil jetable ; on clique dans le
 * champ par CDP Input, puis on note pendant quelques secondes ce que devient la sélection, la
 * valeur, le focus, et chaque réécriture de `value`.
 *
 * Usage : node outils/sonder-adresse-selection.mjs [url]   (TRAME_BINAIRE, TRAME_PORT_ESSAI)
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const URL_ESSAI = process.argv[2] || "https://github.com/anthropics";
const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19521);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-adresse-"));
// Thème « dynamique » (celui de Clément) : l'accent, donc la couleur de la sélection, vient du site.
writeFileSync(join(profil, "reglages.json"), JSON.stringify({ theme: process.env.TRAME_THEME || "dynamique" }));

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: URL_ESSAI,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

try {
  const hote = new URL(URL_ESSAI).hostname;
  const page = await connecter((await attendreCible(PORT_CDP, hote)).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 30000 });
  await pause(3000);
  const barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.evaluer(`(() => {
    const c = document.getElementById("couture");
    window.__journal = [];
    const t0 = performance.now();
    const note = (q) => window.__journal.push(Math.round(performance.now() - t0) + " ms " + q);
    const desc = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    Object.defineProperty(c, "value", {
      get() { return desc.get.call(this); },
      set(v) { if (v !== desc.get.call(this)) note("value change -> " + v); else note("value reecrite (identique)"); desc.set.call(this, v); },
    });
    for (const e of ["focus", "blur", "select", "selectionchange", "mousedown", "mouseup", "click"]) c.addEventListener(e, () => note(e + " sel=" + c.selectionStart + "-" + c.selectionEnd));
    window.addEventListener("blur", () => note("window blur"));
    window.addEventListener("focus", () => note("window focus"));
    return true;
  })()`);
  const r = await barre.evaluer(`(() => { const b = document.getElementById("couture").getBoundingClientRect(); return { x: b.left + 80, y: b.top + b.height / 2, v: document.getElementById("couture").value }; })()`);
  console.log("valeur avant :", r.v);
  for (const type of ["mousePressed", "mouseReleased"]) {
    await barre.envoyer("Input.dispatchMouseEvent", { type, x: r.x, y: r.y, button: "left", clickCount: 1 });
  }
  await pause(300);
  // Glisser pour sélectionner, comme à la souris : du début du champ vers la droite.
  const g = r.x - 70;
  await barre.envoyer("Input.dispatchMouseEvent", { type: "mousePressed", x: g, y: r.y, button: "left", buttons: 1, clickCount: 1 });
  for (let x = g; x <= g + 150; x += 15) {
    await barre.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x, y: r.y, button: "left", buttons: 1 });
    await pause(20);
  }
  await barre.envoyer("Input.dispatchMouseEvent", { type: "mouseReleased", x: g + 150, y: r.y, button: "left", buttons: 0, clickCount: 1 });
  for (let i = 0; i < 10; i++) {
    await pause(500);
    const s = await barre.evaluer(`(() => { const c = document.getElementById("couture"); return c.selectionStart + "-" + c.selectionEnd + " /" + c.value.length + " actif=" + (document.activeElement === c) + " hasFocus=" + document.hasFocus(); })()`);
    console.log(`t+${(i + 1) * 500} ms : ${s}`);
  }
  console.log((await barre.evaluer(`window.__journal.join("\\n")`)) || "(journal vide)");
  const teinte = await barre.evaluer(`(() => { const s = getComputedStyle(document.documentElement); return "theme-color du site : " + (window.etat ? "" : "") + "accent=" + s.getPropertyValue("--accent").trim() + " accent-rgb=" + s.getPropertyValue("--accent-rgb").trim() + " selection=" + getComputedStyle(document.getElementById("couture"), "::selection").backgroundColor; })()`);
  console.log(teinte);
  if (process.env.TRAME_CAPTURE) {
    const { data } = await barre.envoyer("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: 900, height: 50, scale: 1 } });
    writeFileSync(process.env.TRAME_CAPTURE, Buffer.from(data, "base64"));
  }
  console.log("theme-color annoncé :", await page.evaluer(`(document.querySelector('meta[name="theme-color"]') || {}).content || "(aucun)"`));
  barre.fermer();
  page.fermer();
} catch (e) {
  console.log("ECHEC", e.message);
}
try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {}
await pause(1500);
try { rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 }); } catch {}
