// Banc : un site ne lit plus le stockage des extensions des autres sites, ne declenche plus les
// raccourcis ; les vrais gestes et les pages internes marchent toujours.
// Revue de securite du 2026-12-06 (_tools/rapports/2026-12-06-trame-securite-utilisateurs.md).
// Usage : node outils/eprouver-isolement-pages.mjs [trame.exe]   (profil jetable, fenetre cachee)
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, rmSync, existsSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, connecter, pause } from "./cdp.mjs";

const PORT_CDP = 19581, PORT_HTTP = 19583;
const BINAIRE = process.argv[2] || process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-fuite-ext-"));
const VICTIME = `http://banque.localhost:${PORT_HTTP}/`;
const PIRATE = `http://pirate.localhost:${PORT_HTTP}/`;
let echecs = 0;
const ok = (c, quoi) => { console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`); if (!c) echecs += 1; };

const serveur = createServer((req, res) => {
  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
  res.end(`<!doctype html><title>${req.headers.host}</title><p>${req.headers.host}</p>`);
});
await new Promise((r) => serveur.listen(PORT_HTTP, "127.0.0.1", r));

const enfant = spawn(BINAIRE, [], {
  env: { ...process.env, TRAME_PROFIL: profil, TRAME_CACHEE: "1", TRAME_NAV: VICTIME,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1` },
  stdio: "ignore",
});
const pages = async () => (await (await fetch(`http://127.0.0.1:${PORT_CDP}/json`)).json())
  .filter((c) => c.type === "page" && !c.url.includes("surface=")).map((c) => c.url);
const appel = (page, ext, op, payload) => page.evaluer(`new Promise((ok) => {
  const rid = "r" + Math.random();
  window.__trame_reponse = (r, data) => { if (r === rid) ok(JSON.stringify(data)); };
  window.ipc.postMessage(JSON.stringify({ m: "extCall", rid, ext: ${JSON.stringify(ext)}, op: ${JSON.stringify(op)}, payload: ${JSON.stringify(payload)} }));
  setTimeout(() => ok("pas de reponse"), 3000);
})`);
const journal = () => (existsSync(join(profil, "trame.log")) ? readFileSync(join(profil, "trame.log"), "utf8") : "");

try {
  const cible = await attendreCible(PORT_CDP, "banque.localhost");
  const page = await connecter(cible.webSocketDebuggerUrl);
  await page.attendre(`document.readyState === "complete"`, { delai: 20000 });
  await pause(2500); // le Compteur de visites ecrit pour banque.localhost
  await page.envoyer("Page.navigate", { url: PIRATE });
  await page.attendre(`location.hostname === "pirate.localhost" && document.readyState === "complete"`, { delai: 15000 });
  await pause(2000);

  console.log("1. stockage des extensions");
  const lu = await appel(page, "compteur-visites", "storage.get", null);
  console.log(`      pirate lit le compteur : ${lu}`);
  ok(!lu.includes("banque"), "pirate.localhost ne voit pas la visite de banque.localhost");
  ok(lu.includes("pirate.localhost"), "le compteur tient toujours le compte du site lui-meme");
  const ecrit = await appel(page, "saute-pub", "storage.set", { injecte: "par un site" });
  await pause(600);
  const fichier = existsSync(join(profil, "ext-storage.json")) ? readFileSync(join(profil, "ext-storage.json"), "utf8") : "";
  console.log(`      ext-storage.json : ${fichier}`);
  ok(!fichier.includes("injecte"), "une extension qui ne vise pas le site n'ecrit rien");
  ok(/"banque\.localhost":\{"visites":\{"banque\.localhost":1\}\}/.test(fichier), "la visite de banque.localhost est rangee dans sa partition");
  const gros = await appel(page, "compteur-visites", "storage.set", { gros: "x".repeat(70000) });
  await pause(400);
  ok(!readFileSync(join(profil, "ext-storage.json"), "utf8").includes("xxxxxxxxxx"), "une ecriture de plus de 64 Ko est refusee");

  console.log("2. messages imites par la page");
  const avant = await pages();
  await page.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "raccourci", action: "reglages" })), true`);
  await page.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "raccourci", action: "reglages", jeton: "__TRAME_JETON__" })), true`);
  await page.evaluer(`window.__trame_signe("raccourci", "0123456789abcdef0123456789abcdef"), true`);
  await page.evaluer(`document.dispatchEvent(new KeyboardEvent("keydown", { key: ",", ctrlKey: true, bubbles: true })), true`);
  const remplace = await page.evaluer(`(() => { try { window.__trame_signe = () => 1; } catch (e) {} return window.__trame_signe.toString().includes("jeton") })()`);
  await pause(1500);
  ok((await pages()).length === avant.length, "aucun onglet ouvert par un raccourci imite ou une touche simulee");
  ok(remplace, "le relais signe ne se remplace pas");
  ok(/message raccourci d'une page refuse/.test(journal()), "le refus est au journal (avec l'adresse de l'emetteur)");
  console.log("      " + (journal().match(/message raccourci d'une page refuse[^\n]*/) || [""])[0]);

  console.log("3. les vrais gestes marchent");
  await page.envoyer("Input.dispatchKeyEvent", { type: "rawKeyDown", key: ",", code: "Comma", windowsVirtualKeyCode: 188, modifiers: 2 });
  await page.envoyer("Input.dispatchKeyEvent", { type: "keyUp", key: ",", code: "Comma", windowsVirtualKeyCode: 188, modifiers: 2 });
  await pause(2500);
  const apres = await pages();
  console.log(`      pages : ${apres.join(" | ")}`);
  ok(apres.some((u) => u.includes("reglages.html")), "Ctrl+, au clavier ouvre les Reglages");

  console.log("4. une page interne commande toujours");
  const reglages = await connecter((await attendreCible(PORT_CDP, "reglages.html")).webSocketDebuggerUrl);
  await reglages.attendre(`document.readyState === "complete"`, { delai: 10000 });
  await reglages.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "theme", valeur: "ambre" })), true`);
  await pause(1200);
  const r = existsSync(join(profil, "reglages.json")) ? readFileSync(join(profil, "reglages.json"), "utf8") : "";
  ok(/"theme"\s*:\s*"ambre"/.test(r), "les Reglages changent la teinte");
  reglages.fermer();
  page.fermer();
} finally {
  try { execFileSync("taskkill", ["/F", "/T", "/PID", String(enfant.pid)], { stdio: "ignore" }); } catch {}
  serveur.close();
  await pause(1500);
  try { rmSync(profil, { recursive: true, force: true }); } catch {}
}
console.log(echecs ? `${echecs} ECHEC(S)` : "tout est bon");
process.exit(echecs ? 1 : 0);
