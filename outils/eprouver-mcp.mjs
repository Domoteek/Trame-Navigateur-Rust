#!/usr/bin/env node
/**
 * Banc d'essai du SERVEUR MCP sur le vrai binaire (choix « A » de Clément, 2026-12-13 : l'IA lit
 * et pilote Trame).
 *
 *   node outils/eprouver-mcp.mjs
 *
 * Il parle à Trame exactement comme un client MCP (HTTP POST /mcp, JSON-RPC, jeton Bearer) et
 * exige :
 *   1. porte fermée par défaut (rien n'écoute) ; ouverte par l'interrupteur des Réglages ;
 *   2. les quatre verrous : sans jeton 401, mauvais Host 403, GET 405, mauvais chemin 404 ;
 *   3. la lecture : état, fils, onglets, TEXTE réel d'une page, recherche ;
 *   4. actions coupées = ni annoncées ni appelables ; allumées = annoncées ;
 *   5. ouvrir en arrière-plan (l'onglet affiché ne change pas), endormir, réveiller, afficher,
 *      sceller, et les refus (file:, onglet affiché, onglet inconnu) ;
 *   6. la NAVIGATION PRIVÉE n'est jamais décrite, lue, ni visée par une ouverture ;
 *   7. porte refermée = 503, même avec le bon jeton.
 *
 * Réseau : example.com / example.org / example.net. Profil jetable, fenêtre cachée.
 */
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { request } from "node:http";

import { attendreCible, connecter, pause, raccourciClavier } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19497);
const PORT_MCP = Number(process.env.TRAME_MCP_PORT_ESSAI || 19596);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-mcp-"));

let echecs = 0;
const ok = (condition, quoi) => {
  console.log(`  ${condition ? "ok  " : "ECHEC"} ${quoi}`);
  if (!condition) echecs += 1;
};

/** Une requête HTTP brute (pour choisir Host et méthode librement). */
function http({ methode = "POST", chemin = "/mcp", hote = `127.0.0.1:${PORT_MCP}`, jeton, corps }) {
  return new Promise((resoudre) => {
    const donnees = corps === undefined ? "" : JSON.stringify(corps);
    const entetes = { Host: hote, "Content-Type": "application/json", Accept: "application/json, text/event-stream", "Content-Length": Buffer.byteLength(donnees) };
    if (jeton) entetes.Authorization = `Bearer ${jeton}`;
    const r = request({ host: "127.0.0.1", port: PORT_MCP, method: methode, path: chemin, headers: entetes, timeout: 30000 }, (rep) => {
      let texte = "";
      rep.setEncoding("utf8");
      rep.on("data", (m) => (texte += m));
      rep.on("end", () => resoudre({ statut: rep.statusCode, texte }));
    });
    r.on("error", (e) => resoudre({ statut: 0, texte: e.code || e.message }));
    r.on("timeout", () => r.destroy(new Error("delai")));
    r.end(donnees);
  });
}

let jeton = "";
let numero = 0;
async function rpc(method, params) {
  numero += 1;
  const r = await http({ jeton, corps: { jsonrpc: "2.0", id: numero, method, params } });
  if (r.statut !== 200) throw new Error(`${method} : HTTP ${r.statut} ${r.texte}`);
  return JSON.parse(r.texte);
}
/** Appelle un outil ; rend { erreur, texte, valeur }. */
async function outil(nom, args = {}) {
  const r = await rpc("tools/call", { name: nom, arguments: args });
  const texte = r.result?.content?.[0]?.text ?? "";
  let valeur = null;
  try { valeur = JSON.parse(texte); } catch { /* texte d'erreur */ }
  return { erreur: !!r.result?.isError, texte, valeur };
}
/** Une vraie page lue : le titre d'example.* et du texte (la page est servie dans la langue du navigateur). */
const lu = (r) => !r.erreur && /Example Domain/.test(r.valeur?.titre || "") && (r.valeur?.texte || "").length > 100;
const noms = async () => (await rpc("tools/list", {})).result.tools.map((t) => t.name);

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_NAV: "https://example.com/",
    TRAME_MCP_PORT: String(PORT_MCP),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP} --remote-debugging-address=127.0.0.1`,
  },
  stdio: "ignore",
});

const barre = async () => {
  const c = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await c.envoyer("Runtime.enable");
  return c;
};
const envoyer = (b, message) => b.evaluer(`window.ipc.postMessage(${JSON.stringify(JSON.stringify(message))}), true`);
const etatBarre = (b) => b.evaluer(`({ actif: (etat.onglets || []).find((o) => o.actif)?.id, n: (etat.onglets || []).length })`);

try {
  await attendreCible(PORT_CDP, "example.com");
  await pause(3000);
  const b = await barre();

  // 1. Porte fermée par défaut.
  ok((await http({ corps: {} })).statut === 0, "porte fermée par défaut : rien n'écoute");
  await envoyer(b, { m: "mcpActiver", actif: true });
  await pause(800);
  ok(existsSync(join(profil, "mcp.jeton")), "l'interrupteur crée le jeton dans le profil");
  jeton = readFileSync(join(profil, "mcp.jeton"), "utf8").trim();
  ok(jeton.length === 64, "jeton de 32 octets");
  ok(await b.evaluer(`!!etat.reglages.mcpOuvert && etat.reglages.mcpPort === ${PORT_MCP}`), "l'état dit la porte ouverte sur le bon port");

  // 2. Les verrous.
  const corpsPing = { jsonrpc: "2.0", id: 1, method: "ping" };
  ok((await http({ corps: corpsPing })).statut === 401, "sans jeton : 401");
  ok((await http({ corps: corpsPing, jeton: "0".repeat(64) })).statut === 401, "jeton faux : 401");
  ok((await http({ corps: corpsPing, jeton, hote: "evil.example:80" })).statut === 403, "Host étranger (rebinding) : 403");
  ok((await http({ methode: "GET", jeton })).statut === 405, "GET /mcp : 405");
  ok((await http({ chemin: "/autre", corps: corpsPing, jeton })).statut === 404, "autre chemin : 404");

  // 3. Lecture.
  const init = await rpc("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "banc", version: "1" } });
  ok(init.result?.serverInfo?.name === "trame", `initialize : ${init.result?.serverInfo?.name} ${init.result?.serverInfo?.version}`);
  ok((await http({ jeton, corps: { jsonrpc: "2.0", method: "notifications/initialized" } })).statut === 202, "notification : 202 sans corps");
  let liste = await noms();
  ok(liste.length === 7 && !liste.includes("trame_ouvrir"), `actions coupées : ${liste.length} outils, aucun d'action`);
  const etat = await outil("trame_etat");
  ok(!etat.erreur && etat.valeur?.onglets >= 1, `trame_etat : ${etat.valeur?.onglets} onglet(s), ${etat.valeur?.memoire_mo} Mo`);
  const fils = await outil("trame_fils");
  ok(!fils.erreur && fils.valeur?.nombre >= 1, `trame_fils : ${fils.valeur?.nombre} fil(s)`);
  const onglets = await outil("trame_onglets");
  const premier = onglets.valeur?.onglets?.find((o) => o.url.includes("example.com"));
  ok(!!premier, "trame_onglets voit example.com");
  const texte = await outil("trame_texte", { onglet: premier?.id ?? 1 });
  ok(!texte.erreur && lu(texte), `trame_texte lit la vraie page (${texte.valeur?.caracteres ?? texte.texte} caractères : « ${(texte.valeur?.texte || texte.texte).slice(0, 160)} »)`);
  const cherche = await outil("trame_chercher", { q: "example" });
  ok(!cherche.erreur && cherche.valeur?.onglets_et_fils?.length >= 1, `trame_chercher : ${cherche.valeur?.onglets_et_fils?.length} résultat(s)`);
  ok((await outil("trame_texte", { onglet: 999 })).erreur, "onglet inconnu : refus lisible");

  // 4. Actions coupées.
  const coupee = await outil("trame_ouvrir", { url: "https://example.org/" });
  ok(coupee.erreur && /coupées/.test(coupee.texte), "trame_ouvrir refusé tant que « l'IA peut agir » est éteint");
  ok((await etatBarre(b)).n === 1, "et rien ne s'est ouvert");

  await envoyer(b, { m: "mcpActions", actif: true });
  await pause(600);
  liste = await noms();
  ok(liste.length === 12 && liste.includes("trame_sceller"), `actions allumées : ${liste.length} outils annoncés`);

  // 5. Actions.
  const avant = await etatBarre(b);
  const ouvert = await outil("trame_ouvrir", { url: "https://example.org/" });
  const neuf = ouvert.valeur?.onglet;
  await pause(3500);
  const apres = await etatBarre(b);
  ok(!ouvert.erreur && neuf > 0, `trame_ouvrir rend l'onglet ${neuf}`);
  ok(apres.n === avant.n + 1 && apres.actif === avant.actif, `ouvert EN ARRIÈRE-PLAN (affiché : ${avant.actif} → ${apres.actif})`);
  const texteNeuf = await outil("trame_texte", { onglet: neuf });
  ok(!texteNeuf.erreur && lu(texteNeuf), "son texte se lit");
  ok((await outil("trame_ouvrir", { url: "file:///C:/Windows/win.ini" })).erreur, "file:/// refusé");
  ok((await outil("trame_ouvrir", { url: "javascript:alert(1)" })).erreur, "javascript: refusé");

  const dort = await outil("trame_endormir", { onglet: neuf });
  ok(!dort.erreur && dort.valeur?.endormi, "trame_endormir");
  ok(/endormi/.test((await outil("trame_texte", { onglet: neuf })).texte), "un onglet endormi n'a plus de texte (refus expliqué)");
  const reveil = await outil("trame_reveiller", { onglet: neuf });
  ok(!reveil.erreur && reveil.valeur?.reveille, "trame_reveiller");
  await pause(3500);
  ok(lu(await outil("trame_texte", { onglet: neuf })), "réveillé, son texte revient");
  ok((await etatBarre(b)).actif === avant.actif, "réveiller n'a pas changé l'onglet affiché");
  ok((await outil("trame_endormir", { onglet: avant.actif })).erreur, "l'onglet affiché ne s'endort pas");
  const montre = await outil("trame_afficher", { onglet: neuf });
  await pause(800);
  ok(!montre.erreur && (await etatBarre(b)).actif === neuf, "trame_afficher montre l'onglet");
  const filNeuf = (await outil("trame_onglets")).valeur?.onglets?.find((o) => o.id === neuf)?.fil;
  const scelle = await outil("trame_sceller", { fil: filNeuf });
  const capsules = existsSync(join(profil, "capsules")) ? readdirSync(join(profil, "capsules")).length : 0;
  ok(!scelle.erreur && capsules >= 1, `trame_sceller écrit une capsule (${capsules})`);
  ok((await outil("trame_capsules")).valeur?.nombre >= 1, "trame_capsules la voit");

  // 6. Navigation privée : jamais décrite, lue ni visée.
  await envoyer(b, { m: "prive" });
  await pause(2500);
  await envoyer(b, { m: "naviguer", url: "https://example.net/" });
  await pause(3500);
  const prive = await etatBarre(b);
  const vus = (await outil("trame_onglets")).valeur?.onglets || [];
  ok(!vus.some((o) => o.id === prive.actif), `l'onglet privé ${prive.actif} n'est pas listé`);
  ok(!vus.some((o) => o.url.includes("example.net")), "son adresse n'apparaît nulle part");
  const textePrive = await outil("trame_texte", { onglet: prive.actif });
  ok(textePrive.erreur && /privé/.test(textePrive.texte), "son texte est refusé");
  // (la réponse répète la requête : seuls les résultats comptent)
  const trouve = (await outil("trame_chercher", { q: "example.net" })).valeur || {};
  ok(!JSON.stringify([trouve.onglets_et_fils, trouve.memoire_lecture]).includes("example.net"), "la recherche ne le trouve pas");
  const etatPrive = await outil("trame_etat");
  ok(etatPrive.valeur?.onglet_actif === null, "trame_etat ne nomme pas l'onglet actif quand il est privé");
  ok((await outil("trame_afficher", { onglet: prive.actif })).erreur, "trame_afficher refuse l'onglet privé");
  const horsPrive = await outil("trame_ouvrir", { url: "https://example.org/?depuis-prive" });
  await pause(2000);
  const filHors = (await outil("trame_onglets")).valeur?.onglets?.find((o) => o.id === horsPrive.valeur?.onglet);
  ok(!horsPrive.erreur && !!filHors, `privé affiché : l'ouverture va dans un fil lisible (fil ${filHors?.fil}), jamais le privé`);

  // Les Réglages montrent la porte, et le jeton au clic seulement.
  await raccourciClavier(b, "reglages");
  const r = await connecter((await attendreCible(PORT_CDP, "reglages")).webSocketDebuggerUrl);
  await r.envoyer("Runtime.enable");
  await r.attendre(`!!document.getElementById("txt-mcp-adresse") && document.getElementById("txt-mcp-adresse").textContent.includes("${PORT_MCP}")`, { delai: 15000, quoi: "adresse du serveur dans les Réglages" });
  ok(await r.evaluer(`document.getElementById("txt-mcp-adresse").textContent.includes("lecture et actions")`), "Réglages : adresse et « lecture et actions »");
  ok(await r.evaluer(`document.getElementById("bascule-mcp").classList.contains("on") && document.getElementById("bascule-mcp-actions").classList.contains("on")`), "Réglages : les deux interrupteurs allumés");
  ok(await r.evaluer(`document.getElementById("txt-mcp-jeton").textContent.startsWith("•")`), "Réglages : jeton masqué avant le clic");
  await r.evaluer(`document.getElementById("btn-mcp-jeton").click(), true`);
  await r.attendre(`document.getElementById("txt-mcp-jeton").textContent === ${JSON.stringify(jeton)}`, { delai: 5000, quoi: "jeton affiché" });
  ok(true, "Réglages : « Afficher » montre le jeton du profil");
  if (process.env.TRAME_CAPTURE) {
    await r.evaluer(`document.querySelector('#nav a[data-rubrique="confidentialite"]').click(), true`);
    await pause(400);
    await r.evaluer(`document.getElementById("groupe-ia").scrollIntoView({ block: "start" }), document.getElementById("txt-mcp-jeton").textContent = "a3f9…(masqué pour la capture)", true`);
    await pause(400);
    const { data } = await r.envoyer("Page.captureScreenshot", { format: "png" });
    const { writeFileSync } = await import("node:fs");
    writeFileSync(process.env.TRAME_CAPTURE, Buffer.from(data, "base64"));
  }
  r.fermer();

  // 7. Porte refermée.
  await envoyer(b, { m: "mcpActiver", actif: false });
  await pause(600);
  ok((await http({ corps: corpsPing, jeton })).statut === 503, "porte refermée : 503 même avec le bon jeton");
  b.fermer();

  const journal = readFileSync(join(profil, "trame.log"), "utf8");
  ok(/mcp : ACTION ouvrir example\.org/.test(journal), "chaque action est au journal (site seulement)");
  ok(!journal.includes(jeton), "le jeton n'est jamais écrit au journal");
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

console.log(echecs === 0 ? "\nServeur MCP : lecture, actions et exclusions tiennent." : `\n${echecs} vérification(s) en échec.`);
process.exitCode = echecs === 0 ? 0 : 1;
