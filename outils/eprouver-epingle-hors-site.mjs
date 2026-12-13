#!/usr/bin/env node
/**
 * Banc d'essai de l'ONGLET ÉPINGLÉ sur le vrai binaire (choix de Clément, 2026-12-13) :
 * un épinglé garde SON site.
 *
 *   node outils/eprouver-epingle-hors-site.mjs
 *
 * Ce qu'il exige :
 *   1. épingler un onglet le laisse sur son site ;
 *   2. un LIEN suivi dedans vers un autre site ouvre un onglet NORMAL, et l'épinglé ne bouge pas ;
 *   3. la BARRE D'ADRESSE, elle, navigue DANS l'épinglé (on l'a demandé pour cet onglet).
 *
 * Réseau : deux sites publics minuscules (example.com, example.net, example.org). Aucun profil
 * réel n'est touché (TRAME_PROFIL jetable, fenêtre cachée).
 */
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT = Number(process.env.TRAME_PORT_ESSAI || 19498);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-epingle-"));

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

const barre = async () => {
  const c = await connecter((await attendreCible(PORT, "surface=barre")).webSocketDebuggerUrl);
  await c.envoyer("Runtime.enable");
  return c;
};
const onglets = (b) => b.evaluer(`((etat && etat.onglets) || []).map((o) => ({ id: o.id, epingle: o.epingle, actif: o.actif, url: o.url }))`);

try {
  await attendreCible(PORT, "example.com");
  await pause(4000);
  let b = await barre();
  await b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "epingler", id: 1, actif: true }))}), true`);
  await pause(1200);
  ok((await onglets(b))[0].epingle, "l'onglet 1 est épinglé");
  b.fermer();

  // 2. un lien suivi DANS la page (navigation de la webview, pas la barre d'adresse)
  const page = (await cibles(PORT)).find((t) => t.type === "page" && t.url.includes("example.com"));
  const p = await connecter(page.webSocketDebuggerUrl);
  await p.envoyer("Page.enable");
  await p.envoyer("Page.navigate", { url: "https://example.org/" });
  await pause(3000);
  p.fermer();
  b = await barre();
  const apres = await onglets(b);
  const epingle = apres.find((o) => o.id === 1);
  ok(epingle && epingle.url === "https://example.com/", `l'épinglé garde son site (${epingle && epingle.url})`);
  ok(apres.length === 2, `le lien s'est ouvert dans un onglet normal (${apres.length} onglet(s))`);
  const neuf = apres.find((o) => o.id !== 1);
  ok(neuf && neuf.url.startsWith("https://example.org/"), `le nouvel onglet porte l'adresse (${neuf && neuf.url})`);
  ok(neuf && !neuf.epingle, "le nouvel onglet n'est pas épinglé");

  // 3. la barre d'adresse navigue DANS l'épinglé
  await b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "activer", id: 1 }))}), true`);
  await pause(1000);
  await b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify({ m: "naviguer", url: "https://example.net/" }))}), true`);
  await pause(3000);
  const final = await onglets(b);
  const un = final.find((o) => o.id === 1);
  ok(un && un.url.startsWith("https://example.net/"), `la barre d'adresse navigue dans l'épinglé (${un && un.url})`);
  ok(final.length === 2, `elle n'ouvre pas d'onglet de plus (${final.length})`);
  ok(un && un.epingle, "l'onglet est toujours épinglé");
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

console.log(echecs === 0 ? "\nOnglet épinglé : il garde son site." : `\n${echecs} vérification(s) en échec.`);
process.exitCode = echecs === 0 ? 0 : 1;
