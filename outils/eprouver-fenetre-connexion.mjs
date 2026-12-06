#!/usr/bin/env node
/**
 * Banc d'essai des fenêtres de connexion (`window.open` AVEC une taille), sur le vrai binaire.
 *
 * Cas réel du 2026-12-06 : dans n8n, le bouton « Connect » d'une connexion LinkedIn OAuth2 ouvre
 * `window.open(url, "OAuth Authorization", "…width=500,height=700")`. Trame refusait la fenêtre
 * (elle devenait une navigation de l'onglet) : `window.open` rendait `null` et n8n affichait
 * « Sign-in window was blocked ». La page de connexion, elle, n'avait pas d'`opener` à qui
 * renvoyer le résultat.
 *
 * Deux « sites » sans sortir de la machine : l'appli (façon n8n) sur 127.0.0.1, le fournisseur
 * OAuth (façon LinkedIn) sur localhost. Le fournisseur redirige vers le rappel de l'appli, qui
 * répond à la page d'origine par `window.opener.postMessage` ET par un `BroadcastChannel` (n8n
 * utilise l'un ou l'autre selon les versions), puis se ferme avec `window.close()`.
 *
 * Cas :
 *   - directe : `window.open(url, nom, "width=…,height=…")` après un VRAI clic (CDP Input) ;
 *   - vide    : `window.open("", nom, "width=…")` puis la page y met l'adresse (bibliothèques OAuth) ;
 *   - lien    : `window.open(url)` SANS taille → comportement d'avant (décision de la 0.4.97) :
 *               pas de fenêtre à part, l'adresse s'ouvre dans l'onglet d'origine.
 *
 * La fenêtre de connexion est une vraie fenêtre de WebView2 : elle s'affiche une seconde environ
 * (le rappel se ferme aussitôt). Trame, lui, reste caché (TRAME_CACHEE=1, profil jetable).
 * Vérifier d'abord que Clément ne joue pas (premier plan), dans un appel à part.
 *
 * Usage : node outils/eprouver-fenetre-connexion.mjs   (TRAME_BINAIRE=… pour un autre binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19483);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const profil = mkdtempSync(join(tmpdir(), "trame-connexion-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

/** Ce que le serveur a vu : rappels reçus, avec ou sans `opener`. */
const vus = [];

const html = (res, corps) => {
  res.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
  res.end(corps);
};

let port = 0;
const APPLI = () => `http://127.0.0.1:${port}`;
const FOURNISSEUR = () => `http://localhost:${port}`;

// La page de l'appli : un bouton « Connect ». Le BANC clique dessus (vrai geste).
const PAGE_APPLI = (cas) => {
  const autoriser = `${FOURNISSEUR()}/autoriser?state=${cas}`;
  const ouvrir = {
    directe: `const w = window.open(${JSON.stringify(autoriser)}, "OAuth Authorization",
      "scrollbars=no,resizable=yes,status=no,titlebar=no,location=no,toolbar=no,menubar=no,width=500,height=700");`,
    vide: `const w = window.open("", "connexion-${cas}", "width=480,height=640");
      if (w) w.location.href = ${JSON.stringify(autoriser)};`,
    lien: `const w = window.open(${JSON.stringify(`${APPLI()}/arrivee?cas=lien`)});`,
  }[cas];
  return `<!doctype html><title>appli ${cas}</title><body>
  <button id="connect" style="position:fixed;left:20px;top:20px;width:200px;height:60px">Connect</button>
  <script>
  window.__resultats = [];
  window.addEventListener("message", (e) => window.__resultats.push({ par: "opener", donnees: e.data, origine: e.origin }));
  new BroadcastChannel("oauth-callback").onmessage = (e) => window.__resultats.push({ par: "canal", donnees: e.data });
  document.getElementById("connect").addEventListener("click", () => {
    window.__geste = !!(navigator.userActivation && navigator.userActivation.isActive);
    ${ouvrir}
    window.__ouverte = !!w;
    // n8n : « Sign-in window was blocked » quand window.open rend null.
    if (!w) window.__bloquee = true;
  });
  </script>`;
};

const serveur = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  if (u.pathname === "/appli") return html(res, PAGE_APPLI(u.searchParams.get("cas")));
  if (u.pathname === "/autoriser") {
    // Le fournisseur (autre site) renvoie vers le rappel de l'appli, comme LinkedIn vers n8n.
    const state = u.searchParams.get("state");
    res.writeHead(302, { location: `${APPLI()}/rappel?code=code-${state}&state=${state}` });
    return res.end();
  }
  if (u.pathname === "/rappel") {
    const code = u.searchParams.get("code");
    return html(
      res,
      `<!doctype html><title>rappel</title><p>connexion faite</p><script>
      const a = !!window.opener;
      fetch("/vu?opener=" + (a ? 1 : 0) + "&code=" + ${JSON.stringify(code)});
      if (a) window.opener.postMessage({ code: ${JSON.stringify(code)} }, "*");
      new BroadcastChannel("oauth-callback").postMessage({ code: ${JSON.stringify(code)} });
      setTimeout(() => window.close(), 400);
      </script>`
    );
  }
  if (u.pathname === "/vu") {
    vus.push({ opener: u.searchParams.get("opener") === "1", code: u.searchParams.get("code") });
    res.writeHead(204);
    return res.end();
  }
  html(res, `<!doctype html><title>${u.pathname.slice(1)}</title><p>${u.pathname}</p>`);
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
port = serveur.address().port;

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT_CDP}`,
  },
  stdio: "ignore",
});
// Un Trame caché ignore `taskkill` sans /F : il resterait vivant avec son port de débogage.
const tuer = () => {
  try {
    execFileSync("taskkill", ["/F", "/PID", String(enfant.pid)], { stdio: "ignore" });
  } catch {
    /* deja parti */
  }
};

const pages = async () =>
  (await cibles(PORT_CDP))
    .filter((t) => t.type === "page" && !t.url.includes("surface=") && !t.url.startsWith("devtools"))
    .map((t) => t.url);

let barre;
async function aller(url) {
  await barre.evaluer(`(() => {
    const c = document.getElementById("couture");
    c.focus();
    c.value = ${JSON.stringify(url)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: false, bubbles: true, cancelable: true }));
  })()`);
}

/** Ouvre l'appli du cas, clique vraiment sur « Connect », rend la session CDP de la page. */
async function cliquerConnect(cas) {
  await aller(`${APPLI()}/appli?cas=${cas}`);
  await pause(3500);
  const cible = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.endsWith(`/appli?cas=${cas}`));
  if (!cible) throw new Error(`page de l'appli (${cas}) introuvable`);
  const page = await connecter(cible.webSocketDebuggerUrl);
  await page.envoyer("Runtime.enable");
  const coin = await page.evaluer(`(() => {
    const r = document.getElementById("connect").getBoundingClientRect();
    return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) };
  })()`);
  for (const type of ["mousePressed", "mouseReleased"]) {
    await page.envoyer("Input.dispatchMouseEvent", { type, x: coin.x, y: coin.y, button: "left", clickCount: 1 });
  }
  return page;
}

try {
  barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(3000);

  for (const cas of ["directe", "vide"]) {
    const page = await cliquerConnect(cas);
    // La fenêtre apparaît, suit la redirection, répond, puis se ferme d'elle-même.
    let fenetreVue = false;
    const fin = Date.now() + 8000;
    while (Date.now() < fin) {
      const p = await pages();
      // À part = le rappel ET la page de l'appli en même temps (sinon c'est l'onglet qui est parti).
      if (p.some((u) => u.includes("/rappel?code=code-" + cas)) && p.some((u) => u.endsWith(`/appli?cas=${cas}`))) fenetreVue = true;
      // Fenêtre refusée (avant le correctif) : l'onglet de l'appli part chez le fournisseur.
      const r = await page.evaluer("(window.__resultats || []).length").catch(() => 0);
      if (r >= 2 && fenetreVue) break;
      await pause(200);
    }
    await pause(2000);
    const etat = await page
      .evaluer(
        "({ ici: location.href, geste: window.__geste, ouverte: window.__ouverte, bloquee: !!window.__bloquee, resultats: window.__resultats || [] })"
      )
      .catch((e) => ({ ici: String(e.message), resultats: [] }));
    const p = await pages();
    page.fermer();
    const vu = vus.filter((v) => v.code === `code-${cas}`);
    console.log(`\n${cas}`);
    console.log("   page :", JSON.stringify(etat));
    console.log("   rappels :", JSON.stringify(vu), " pages :", JSON.stringify(p));
    ok(etat.geste === true, "la page voit le geste (activation utilisateur)");
    ok(etat.ouverte === true && !etat.bloquee, "window.open rend une fenêtre (plus de « Sign-in window was blocked »)");
    ok(fenetreVue, "la fenêtre de connexion s'ouvre à part, et suit la redirection du fournisseur");
    ok(vu.length === 1 && vu[0].opener, "la page de rappel a un window.opener");
    ok(
      etat.resultats.some((r) => r.par === "opener" && r.donnees?.code === `code-${cas}` && r.origine === APPLI()),
      "la page d'origine reçoit le résultat par postMessage"
    );
    ok(etat.resultats.some((r) => r.par === "canal" && r.donnees?.code === `code-${cas}`), "… et par BroadcastChannel");
    ok(!p.some((u) => u.includes("/rappel") || u.includes("/autoriser")), "la fenêtre de connexion s'est refermée");
    ok(p.some((u) => u.endsWith(`/appli?cas=${cas}`)), "la page d'origine reste dans son onglet");
  }

  // Sans taille : rien ne change (0.4.72 / 0.4.97) — pas de fenêtre, l'onglet d'origine y va.
  const page = await cliquerConnect("lien");
  await pause(3500);
  const p = await pages();
  page.fermer();
  console.log("\nlien (sans taille)");
  console.log("   pages :", JSON.stringify(p));
  ok(p.filter((u) => u.includes("/arrivee?cas=lien")).length === 1, "une seule page pour l'adresse (pas de fenêtre en plus)");
  ok(!p.some((u) => u.endsWith("/appli?cas=lien")), "elle s'ouvre dans l'onglet d'origine, comme avant");
} finally {
  tuer();
  serveur.close();
  await pause(800);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* profil encore verrouille : il restera dans Temp */
  }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout est bon");
process.exit(echecs ? 1 : 0);
