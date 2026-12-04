#!/usr/bin/env node
/**
 * Banc du RELEVÉ d'un chargement bloqué (2026-12-04). Quand le premier chargement d'un onglet ne
 * finit pas en 30 s, Trame le recharge (`secours_chargement`) ; il écrit d'abord au journal ce qui
 * coince : état du document, service worker, images en attente par site.
 *
 * Le banc sert une page dont trois images ne répondent jamais (le serveur garde la connexion
 * ouverte), plus deux images normales, dans un Trame caché sur profil jetable, puis lit la ligne
 * « releve du chargement bloque » dans le journal du profil.
 *
 * Usage : node outils/eprouver-releve-blocage.mjs   (TRAME_BINAIRE=… pour un autre binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const PORT = Number(process.env.TRAME_PORT_ESSAI || 19485);
const profil = mkdtempSync(join(tmpdir(), "trame-releve-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64"
);
const pendues = [];
const serveur = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  if (u.pathname.startsWith("/pendue/")) {
    pendues.push(res); // jamais de réponse
    return;
  }
  if (u.pathname.startsWith("/img/")) {
    res.writeHead(200, { "content-type": "image/png" });
    res.end(PNG);
    return;
  }
  res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  const port = serveur.address().port;
  res.end(`<!doctype html><title>banc releve</title><body>
<img src="/img/1.png"><img src="/img/2.png">
<img src="http://localhost:${port}/pendue/1.png"><img src="http://localhost:${port}/pendue/2.png"><img src="http://localhost:${port}/pendue/3.png">
</body>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const PAGE = `http://127.0.0.1:${serveur.address().port}/banc-releve`;

// Le secours ne vise que l'onglet RÉVEILLÉ depuis la session (comme le Gmail de Clément) : la
// page entre donc par une session écrite d'avance, onglet affiché.
const t0 = Date.now();
writeFileSync(
  join(profil, "session.json"),
  JSON.stringify({
    actif: 1,
    defilement_lie: false,
    rail_replie: false,
    ratio_cote: 0.5,
    prochain_fil: 2,
    prochain_onglet: 2,
    fils: [{ id: 1, nom: "banc", auto_nom: false, cree_le: t0, actif_le: t0, prive: false, replie: false }],
    onglets: [{ id: 1, fil: 1, url: PAGE, titre: "banc releve", favicon: "", parent: null, declencheur: "lien",
      a_lire: false, ancre: false, cree_le: t0, dernier_focus: t0, nb_focus: 1, temps_actif_ms: 0, defilement: 0, vitalite: 1 }],
  })
);

const enfant = spawn(BINAIRE, [], {
  env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` },
  stdio: "ignore",
});
const tuer = () => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};

try {
  const barre = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(2500);
  // 30 s de délai du secours, plus la marge du tic.
  let ligne = null;
  for (let i = 0; i < 50 && !ligne; i++) {
    await pause(1000);
    const journal = readFileSync(join(profil, "trame.log"), "utf8").split(/\r?\n/);
    ligne = journal.find((l) => l.includes("releve du chargement bloque")) || null;
  }
  const journal = readFileSync(join(profil, "trame.log"), "utf8").split(/\r?\n/);
  console.log("\n" + journal.filter((l) => /sans fin|releve/.test(l)).join("\n"));
  ok(journal.some((l) => l.includes("premier chargement sans fin")), "le secours se déclenche");
  ok(!!ligne, "le relevé est écrit au journal");
  ok(!!ligne && ligne.includes('"document":"interactive"'), "il dit que le document n'a pas fini");
  ok(!!ligne && ligne.includes("imagesEnAttente\":\"3 : localhost×3"), "il nomme le site des 3 images en attente");
  ok(!!ligne && !ligne.includes("/pendue/"), "aucune adresse complète, seulement des sites");
} finally {
  tuer();
  for (const r of pendues) r.destroy();
  serveur.close();
  await pause(1000);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* profil encore verrouille */
  }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout est bon");
process.exit(echecs ? 1 : 0);
