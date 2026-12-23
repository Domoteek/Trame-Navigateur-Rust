#!/usr/bin/env node
/**
 * Banc d'essai de l'AJUSTEMENT À LA LARGEUR (demande de Clément, 2026-11-28), sur le vrai binaire.
 *
 * Fenêtre de 1 434 × 895 (celle de la capture d'AliExpress), Trame caché. Vérifié :
 *   1. une page de 1 300 px de large est dézoomée juste assez : plus de défilement horizontal ;
 *   2. une page d'un AUTRE site, étroite, revient à 100 % ;
 *   3. une page démesurée (3 000 px) n'est pas dézoomée (illisible) : elle défile ;
 *   4. Ctrl+0 sur une page large : remise à 100 %, et plus d'ajustement sur ce site (un autre
 *      site l'est de nouveau : le vrai site en 5 s'ouvre dans le même onglet).
 *   5. une page ÉLASTIQUE (100vw sous la barre de défilement, ou 110 % de la vue) reste à 100 %
 *      (spotify.com descendait à 67 % cran par cran, 2026-12-23).
 *
 * Usage : node outils/eprouver-ajuster.mjs [url]   (TRAME_BINAIRE=… pour un autre binaire ;
 *         une url en argument ajoute la mesure d'un vrai site, ex. https://fr.aliexpress.com)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19481);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
// `--exe chemin` (passé par tout-eprouver) : le binaire arrive aussi par TRAME_BINAIRE, on saute l'option.
const VRAI_SITE = process.argv.slice(2).filter((a, i, t) => !a.startsWith("--") && !(t[i - 1] || "").startsWith("--"))[0];
const profil = mkdtempSync(join(tmpdir(), "trame-ajuster-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

const serveur = http.createServer((req, res) => {
  const params = new URL(req.url, "http://x").searchParams;
  const largeur = Number(params.get("l") || 0);
  const vw = Number(params.get("vw") || 0);
  res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  res.end(`<!doctype html><title>banc ajuster ${largeur}</title>
<style>body{margin:0;font:16px sans-serif}${largeur ? `main{min-width:${largeur}px}` : ""}${vw ? `main{width:${vw}vw;height:3000px}` : ""}</style>
<main><p>page ${largeur || "souple"}</p></main>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const port = serveur.address().port;

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_TAILLE: "1434x895",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP}`,
  },
  stdio: "ignore",
});
const tuer = () => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};

async function pageDe(contient, essais = 90) {
  for (let i = 0; i < essais; i++) {
    const c = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes(contient));
    if (c) {
      const cdp = await connecter(c.webSocketDebuggerUrl);
      await cdp.envoyer("Runtime.enable");
      return cdp;
    }
    await pause(400);
  }
  throw new Error(`aucune page dont l'adresse contient ${contient}`);
}

let barre;
async function aller(url, contient = url) {
  await barre.evaluer(`(() => {
    const c = document.getElementById("couture");
    c.focus();
    c.value = ${JSON.stringify(url)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  })()`);
  const page = await pageDe(contient);
  await pause(3500);
  return page;
}
const mesure = (page) =>
  page.evaluer(`({ vue: document.documentElement.clientWidth, page: document.documentElement.scrollWidth, dpr: devicePixelRatio })`);

try {
  barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(3000);

  const souple = await aller(`http://127.0.0.1:${port}/?l=0`, "l=0");
  const base = await mesure(souple);
  console.log("\nréférence (page souple) :", JSON.stringify(base));

  console.log("\n1. page de 1 300 px");
  const large = await aller(`http://127.0.0.1:${port}/?l=1300`, "l=1300");
  const m1 = await mesure(large);
  console.log("   ", JSON.stringify(m1), `zoom ≈ ${Math.round((m1.dpr / base.dpr) * 100)} %`);
  ok(m1.page <= m1.vue + 4, "plus de défilement horizontal");
  ok(m1.dpr < base.dpr && m1.dpr / base.dpr >= 0.67, "dézoomée, mais pas sous 67 %");

  console.log("\n2. autre site, page étroite");
  const autre = await aller(`http://localhost:${port}/?l=0&autre`, "autre");
  const m2 = await mesure(autre);
  console.log("   ", JSON.stringify(m2));
  ok(Math.abs(m2.dpr - base.dpr) < 0.001, "revenue à 100 %");

  console.log("\n3. page de 3 000 px");
  const enorme = await aller(`http://127.0.0.1:${port}/?l=3000`, "l=3000");
  const m3 = await mesure(enorme);
  console.log("   ", JSON.stringify(m3));
  ok(Math.abs(m3.dpr - base.dpr) < 0.001 && m3.page > m3.vue, "pas dézoomée : elle défile");

  console.log("\n4. Ctrl+0 sur une page large");
  const large2 = await aller(`http://localhost:${port}/?l=1300&ctrl0`, "ctrl0");
  const avant = await mesure(large2);
  await large2.envoyer("Input.dispatchKeyEvent", { type: "keyDown", key: "0", code: "Digit0", windowsVirtualKeyCode: 48, modifiers: 2 });
  await large2.envoyer("Input.dispatchKeyEvent", { type: "keyUp", key: "0", code: "Digit0", windowsVirtualKeyCode: 48, modifiers: 2 });
  await pause(3000);
  const m4 = await mesure(large2);
  console.log("    avant", JSON.stringify(avant), "après", JSON.stringify(m4));
  ok(avant.dpr < base.dpr, "d'abord ajustée");
  ok(Math.abs(m4.dpr - base.dpr) < 0.001, "Ctrl+0 la remet à 100 % et elle y reste");
  const m4b = await mesure(await aller(`http://localhost:${port}/?l=1300&ctrl0-encore`, "ctrl0-encore"));
  ok(Math.abs(m4b.dpr - base.dpr) < 0.001, "même site, autre page : toujours pas ajustée");

  console.log("\n5. pages élastiques");
  // Deux noms d'hôte : le site 4 a gardé un zoom choisi à la main, il ne prouverait rien.
  for (const [vw, hote] of [[100, "127.0.0.1"], [110, "elastique.localhost"]]) {
    const page = await aller(`http://${hote}:${port}/?vw=${vw}`, `vw=${vw}`);
    await pause(6000);
    const m = await mesure(page);
    console.log(`    ${vw}vw`, JSON.stringify(m), `zoom ≈ ${Math.round((m.dpr / base.dpr) * 100)} %`);
    ok(m.page > m.vue, `${vw}vw : la page déborde bien (le cas est réel)`);
    ok(Math.abs(m.dpr - base.dpr) < 0.001, `${vw}vw : reste à 100 %`);
  }

  if (VRAI_SITE) {
    console.log(`\n6. vrai site : ${VRAI_SITE}`);
    const vrai = await aller(VRAI_SITE, new URL(VRAI_SITE).host);
    await pause(5000);
    const m5 = await mesure(vrai);
    console.log("   ", JSON.stringify(m5), `zoom ≈ ${Math.round((m5.dpr / base.dpr) * 100)} %`);
    ok(m5.page <= m5.vue + 4, "plus de défilement horizontal");
  }
} finally {
  tuer();
  serveur.close();
  await pause(800);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* le ménage de Windows reprendra le dossier */
  }
}

console.log(echecs === 0 ? "\nAjustement à la largeur : bon." : `\n${echecs} vérification(s) en échec.`);
process.exitCode = echecs === 0 ? 0 : 1;
