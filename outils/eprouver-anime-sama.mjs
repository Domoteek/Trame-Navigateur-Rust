#!/usr/bin/env node
/**
 * Banc d'essai d'une page d'épisode d'anime-sama.to, sur le vrai site, en Trame cachée (ne vole
 * pas le focus), profil neuf.
 *
 * Constat du 2026-12-07 : un clic dans le lecteur VOE déclenchait une pub « popunder »
 * (`window.open` sans taille vers un autre site) ; Trame refusait la fenêtre puis chargeait son
 * adresse DANS l'onglet : la page de l'épisode était remplacée par la pub. Désormais une fenêtre
 * surgissante vers un autre site est bloquée, avec un toast « Ouvrir à côté ».
 *
 * Vérifie :
 *  1. le paquet du zappeur « Anime-Sama sans encarts de pub » est installé et masque les encarts ;
 *  2. chaque lecteur proposé (épisodes 1 et 2) lit la vidéo : temps qui avance, image non nulle
 *     (VOE excepté : il piège les outils de débogage, on ne l'interroge pas, on le clique) ;
 *  3. un clic dans le lecteur VOE ne fait pas quitter l'épisode ; si une fenêtre surgissante est
 *     demandée, elle est bloquée, annoncée, et « Ouvrir à côté » l'ouvre dans un onglet à part.
 *
 * Usage : node outils/eprouver-anime-sama.mjs [adresse d'une page d'épisode]
 *         (TRAME_BINAIRE, TRAME_PORT_ESSAI ; le dossier ui/ doit être à côté du binaire)
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { cibles, attendreCible, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19651);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const EPISODE = process.argv[2] || "https://anime-sama.to/catalogue/reincarnated-as-a-sword/saison2/vostfr/";
const profil = mkdtempSync(join(tmpdir(), "trame-anime-sama-"));
writeFileSync(join(profil, "reglages.json"), JSON.stringify({ anti_pistage: "equilibree", pistage_revu: true }));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};
const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");
const pages = async () => (await cibles(PORT)).filter((t) => t.type === "page" && !t.url.includes("trame.localhost"));

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: EPISODE,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

try {
  const page = await connecter((await attendreCible(PORT, "anime-sama")).webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete" && !!document.querySelector('#selectLecteurs')`, { delai: 45000 });
  await pause(4000);
  const choisir = (sel, i) => page.evaluer(`(()=>{const s=document.querySelector('${sel}'); s.selectedIndex=${i}; s.dispatchEvent(new Event('change',{bubbles:true}));})()`);

  // 1. Paquet du zappeur
  console.log("\n1. Encarts de pub");
  const zap = JSON.parse(readFileSync(join(profil, "zap.json"), "utf8").replace(/^﻿/, ""));
  ok(zap.filter((r) => r.paquet === "anime-sama-sans-pub" && r.actif !== false).length === 4, "paquet « Anime-Sama sans encarts de pub » installé (4 règles allumées)");
  const encarts = await page.evaluer(`[...document.querySelectorAll('.ad-container, #ctAnnoncePub')].map(e => getComputedStyle(e).display)`);
  console.log(`      encarts trouvés : ${encarts.length}, affichage : ${JSON.stringify(encarts)}`);
  ok(encarts.length > 0 && encarts.every((d) => d === "none"), "encarts et annonce masqués");
  ok(await page.evaluer(`getComputedStyle(document.querySelector('#playerDF')).display !== 'none'`), "le lecteur, lui, reste affiché");

  // 2. Chaque lecteur
  console.log("\n2. Lecteurs");
  let voe = null;
  for (const ep of [0, 1]) {
    await choisir("#selectEpisodes", ep);
    await pause(3000);
    const lecteurs = await page.evaluer(`[...document.querySelectorAll('#selectLecteurs option')].map(o=>({nom:o.text, cache:o.hidden, hs:/\\(HS\\)/.test(o.text)}))`);
    for (let i = 0; i < lecteurs.length; i++) {
      const l = lecteurs[i];
      const nom = `épisode ${ep + 1}, ${l.nom}`;
      if (l.cache) continue;
      if (l.hs) {
        console.log(`  --   ${nom} : marqué hors service par le site, pas essayé`);
        continue;
      }
      const avant = await page.evaluer(`document.querySelector('#playerDF').src`);
      await choisir("#selectLecteurs", i);
      let src = avant;
      for (let k = 0; k < 16 && src === avant; k++) {
        await pause(500);
        src = await page.evaluer(`document.querySelector('#playerDF').src`);
      }
      if (/VOE/.test(l.nom)) {
        voe ??= { ep, i, nom };
        console.log(`  --   ${nom} : essayé au clic (partie 3)`);
        continue;
      }
      await pause(5000);
      const cadre = (await cibles(PORT)).filter((t) => t.type === "iframe" && !/anime-sama|trame/.test(t.url)).pop();
      if (!cadre) {
        ok(false, `${nom} : aucun cadre de lecteur (${src})`);
        continue;
      }
      const c = await connecter(cadre.webSocketDebuggerUrl);
      try {
        await c.evaluer(`(async()=>{const v=document.querySelector('video'); if(!v) return; v.muted=true; try{await v.play()}catch(e){}})()`);
        await pause(9000);
        const e = await c.evaluer(`(()=>{const v=document.querySelector('video'); return v&&{t:v.currentTime, h:v.videoHeight, err:v.error&&v.error.code}})()`);
        ok(e && e.t > 3 && e.h > 0 && !e.err, `${nom} lit la vidéo (${e ? `${e.t.toFixed(1)} s, ${e.h}p` : "pas de vidéo"}, ${new URL(cadre.url).host})`);
      } catch (err) {
        ok(false, `${nom} : ${err.message}`);
      }
      c.fermer();
    }
  }

  // 3. Clic dans VOE
  console.log("\n3. Clic dans le lecteur VOE");
  if (!voe) {
    console.log("  --   pas de lecteur VOE sur cette page");
  } else {
    await choisir("#selectEpisodes", voe.ep);
    await pause(2500);
    await choisir("#selectLecteurs", voe.i);
    await pause(8000);
    const r = await page.evaluer(`(()=>{const f=document.querySelector('#playerDF'); f.scrollIntoView({block:'center'}); const b=f.getBoundingClientRect(); return {x:b.x+b.width/2, y:b.y+b.height/2}})()`);
    await pause(600);
    const avantLog = journal().length;
    for (let n = 0; n < 3; n++) {
      for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) await page.envoyer("Input.dispatchMouseEvent", { type, x: r.x, y: r.y, button: "left", clickCount: 1 });
      await pause(4000);
    }
    const apres = journal().slice(avantLog);
    const lignes = apres.split("\n").filter((x) => /surgissante|nouvelle fenetre|fenêtre/.test(x));
    lignes.forEach((x) => console.log(`      journal : ${x.trim()}`));
    // Le toast d'abord : il ne reste que 9 s.
    const bloquee = /fenêtre surgissante vers un autre site bloquée : (\S+)/.exec(apres);
    const barre = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
    if (bloquee) {
      const toast = await barre.evaluer(`(()=>{const t=document.getElementById('toast'); return t && {txt:t.textContent, vis:t.classList.contains('visible'), bouton:!!t.querySelector('.toast-action')}})()`);
      console.log(`      toast : ${JSON.stringify(toast)}`);
      ok(toast && toast.vis && toast.bouton && toast.txt.includes(bloquee[1]), "toast « Fenêtre surgissante bloquée » avec bouton « Ouvrir à côté »");
    }
    // VOE lit-il ? Deux captures de la zone du lecteur à 3 s d'écart : l'image doit changer.
    const zone = await page.evaluer(`(()=>{const b=document.querySelector('#playerDF').getBoundingClientRect(); return {x:b.x+scrollX, y:b.y+scrollY, width:b.width, height:b.height, scale:0.5}})()`);
    const cliche = async () => (await page.envoyer("Page.captureScreenshot", { format: "png", clip: zone })).data;
    const c1 = await cliche();
    await pause(3000);
    const c2 = await cliche();
    if (process.env.TRAME_CAPTURE) writeFileSync(process.env.TRAME_CAPTURE, Buffer.from(c2, "base64"));
    ok(c1 !== c2, "VOE lit la vidéo après le clic (l'image du lecteur change)");
    const ici = await page.evaluer(`location.href`).catch(() => "(page perdue)");
    ok(ici.includes("anime-sama.to/catalogue"), `l'onglet reste sur l'épisode (${ici.slice(0, 70)})`);
    if (!bloquee) {
      console.log("  --   aucune fenêtre surgissante demandée pendant ces clics (la régie n'en ouvre pas à chaque fois)");
    } else {
      const avant = (await pages()).length;
      await barre.evaluer(`document.querySelector('#toast .toast-action').click()`);
      await pause(3000);
      const apresPages = await pages();
      console.log(`      onglets : ${apresPages.map((p) => new URL(p.url).host).join(", ")}`);
      ok(apresPages.length === avant + 1 && apresPages.some((p) => p.url.includes("anime-sama.to/catalogue")), "« Ouvrir à côté » ouvre la pub dans un AUTRE onglet, l'épisode reste");
    }
    barre.fermer();
  }
  page.fermer();
} catch (e) {
  ok(false, e.message);
}

try {
  execFileSync("taskkill", ["/PID", String(enfant.pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  /* deja parti */
}
await pause(2500);
try {
  rmSync(profil, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
} catch {
  console.log(`      (profil gardé : ${profil})`);
}
console.log(echecs ? `\n${echecs} échec(s)` : "\nTout passe.");
process.exit(echecs ? 1 : 0);
