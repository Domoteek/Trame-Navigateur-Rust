#!/usr/bin/env node
/**
 * Banc d'essai de « Nuit douce », sur le vrai binaire (Trame caché, profil jetable, extension
 * allumée par la sonde `TRAME_EXT_ETAT=nuit-douce`).
 *
 * Défaut du 2026-12-06 (Clément, clem-informatique.com en mode clair) : le fond du site est peint
 * sur un CONTENEUR (`<div class="min-h-screen bg-paper">`) et sur des cartes claires, pas sur
 * body. Nuit douce forçait le texte en clair (h1, p) sans assombrir ce fond : texte presque blanc
 * sur fond clair, le `span` du h1 resté noir, l'étiquette HydraNext délavée.
 *
 * Pages :
 *   - vitrine          : imite la vitrine (conteneur clair, cartes claires, span coloré, bouton
 *                        jaune #FFC629, étiquette teintée, carte ajoutée après coup comme React) ;
 *   - wiki             : imite Wikipédia (body blanc, conteneurs SANS fond, infobox #f8f9fa) :
 *                        aucun élément sans fond ne doit en recevoir un (les « carrés sombres ») ;
 *   - boutique         : imite Amazon (2026-12-07) : photo à fond blanc et carte ENTIÈRE en
 *                        `mix-blend-mode: multiply` sur une tuile gris clair, étiquette rouge à
 *                        texte blanc dans la carte, titre au `!important` plus spécifique ;
 *   - choix            : (2026-12-07) le sélecteur du zappeur avec Nuit douce, sur une grande
 *                        page dont html change de classe à chaque mouvement de souris (comme
 *                        Amazon) : Nuit douce ne retraite pas la page pendant le choix, ne touche
 *                        pas aux éléments du sélecteur, et le menu s'ouvre puis se ferme ;
 *   - sombre           : page déjà sombre par body -> Nuit douce se retire ;
 *   - sombre-conteneur : page sombre par un conteneur (body transparent) -> se retire aussi ;
 *   - le vrai Wikipédia (réseau), si joignable.
 *
 * Critère de lisibilité : contraste WCAG >= 4,5 entre la couleur de chaque élément qui porte du
 * texte et le premier fond opaque derrière lui.
 *
 * Usage : node outils/eprouver-nuit-douce.mjs [--sans-reseau]   (TRAME_BINAIRE=… pour un autre binaire)
 */
import http from "node:http";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { attendreCible, cibles, connecter, pause } from "./cdp.mjs";

const PORT_CDP = Number(process.env.TRAME_PORT_ESSAI || 19487);
const BINAIRE = process.env.TRAME_BINAIRE || join(process.cwd(), "target", "release", "trame.exe");
const SANS_RESEAU = process.argv.includes("--sans-reseau");
const profil = mkdtempSync(join(tmpdir(), "trame-nuit-"));

let echecs = 0;
const ok = (c, quoi) => {
  console.log(`  ${c ? "ok  " : "ECHEC"} ${quoi}`);
  if (!c) echecs += 1;
};

// `data-origine="clair"` : l'élément peint lui-même un fond clair (le seul qui puisse être assombri).
const PAGES = {
  vitrine: `<!doctype html><html><head><title>vitrine</title><style>
    body { margin: 0; font-family: sans-serif }
    .paper { min-height: 100vh; background: rgb(244 242 236); color: rgb(26 26 24) }
    .ink { color: rgb(26 26 24) } .muted { color: rgb(70 68 62) }
    .panel { background: rgb(250 248 242); padding: 12px; width: 260px; margin: 12px }
    .tint { background: rgb(255 240 196); color: rgb(26 26 24); padding: 4px }
    .signal { background: rgb(255 198 41); color: rgb(26 26 24); padding: 10px; border: 0 }
  </style></head><body><div class="paper" data-origine="clair">
    <section><h1 class="ink">Vous l'avez<br>imaginé.<br><span class="ink">Je le construis.</span></h1>
    <p class="muted">Votre logiciel existe déjà mais il lui manque des options ?</p>
    <button class="signal" id="jaune">Regardons <strong>ensemble</strong></button>
    <div class="panel" data-origine="clair"><span class="tint">HydraNext</span><div class="ink">Caisse et balance</div></div>
    <div id="tard"></div></section></div>
    <script>setTimeout(() => { document.getElementById("tard").innerHTML =
      '<div class="panel" data-origine="clair" id="carte-tard"><h3 class="ink">Arrivée après coup</h3><p class="muted">Rendu tardif, comme React.</p></div>'; }, 600);</script>
  </body></html>`,
  wiki: `<!doctype html><html><head><title>wiki</title><style>
    body { margin: 0; background: #fff; color: #202122; font-family: sans-serif }
    .infobox { background: #f8f9fa; border: 1px solid #a2a9b1; float: right; width: 250px }
    .bandeau { background: #eaf3ff; padding: 6px } /* tres clair, presque gris */
  </style></head><body data-origine="clair">
    <div id="content"><main><h1>Article</h1><div class="mw-parser-output">
    <table class="infobox" data-origine="clair"><tr><th>Naissance</th><td>1903</td></tr></table>
    <p>Un paragraphe <b>gras</b> et un <a href="#">lien</a>.</p><div class="bandeau" data-origine="clair">Bandeau bleu pâle (fond à lui, assombri)</div><div style="background:#fc3;padding:4px">Accent jaune (gardé)</div>
    <ul><li>Une liste</li></ul><pre>du code</pre></div></main></div></body></html>`,
  sombre: `<!doctype html><title>sombre</title><body style="background:#111;color:#ddd"><h1>Déjà sombre</h1><p>Rien à faire.</p></body>`,
  boutique: `<!doctype html><html><head><title>boutique</title><style>
    body { margin: 0; background: #fff; color: #0f1111; font-family: sans-serif }
    .tuile { background: #f7f8f8; width: 220px; padding: 10px; display: inline-block; margin: 10px }
    .tuile img { mix-blend-mode: multiply; width: 200px; height: 120px; display: block }
    .carte { mix-blend-mode: multiply; background: #f7f8f8; width: 220px; padding: 10px; display: inline-block; margin: 10px }
    .etiquette { background: #cc0c39; color: #fff; padding: 2px 6px }
    .a-carousel-heading.a-inline-block { color: #333 !important }
  </style></head><body data-origine="clair">
    <h2 class="a-carousel-heading a-inline-block">Offres recommandées pour vous</h2>
    <div class="tuile" data-origine="clair"><img id="photo" alt="" src="data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="200" height="120"><rect width="200" height="120" fill="white"/><circle cx="100" cy="60" r="40" fill="%23e0a030"/></svg>')}"><div>Aspirateur balai</div></div>
    <div class="carte" id="carte" data-origine="clair"><div>Souris sans fil</div><span class="etiquette">Prix plus bas 30j</span></div>
  </body></html>`,
  choix: `<!doctype html><html><head><title>choix</title><style>
    body { margin: 0; background: #fff; color: #222; font: 14px sans-serif }
    .carte { background: #f7f8f8; display: inline-block; width: 90px; height: 40px; margin: 2px; padding: 4px }
  </style></head><body>
    <h1>Une grande page</h1><div id="grille"></div>
    <script>
      const g = document.getElementById("grille");
      for (let i = 0; i < 3000; i++) { const d = document.createElement("div"); d.className = "carte"; d.textContent = "article " + i; g.appendChild(d); }
      // Comme Amazon : une classe de html change au survol.
      let bascule = false;
      addEventListener("mousemove", () => { bascule = !bascule; document.documentElement.classList.toggle("survol", bascule); });
    </script></body></html>`,
  "sombre-conteneur": `<!doctype html><title>sombre-conteneur</title><body style="margin:0">
    <div style="min-height:100vh;background:#1a1a18;color:#f2f0ea"><h1>Sombre par un conteneur</h1><p>Rien à faire.</p></div></body>`,
};

const serveur = http.createServer((req, res) => {
  const nom = new URL(req.url, "http://x").pathname.slice(1);
  res.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
  res.end(PAGES[nom] || "<!doctype html><title>vide</title>");
});
await new Promise((r) => serveur.listen(0, "127.0.0.1", r));
const ICI = `http://127.0.0.1:${serveur.address().port}`;

const enfant = spawn(BINAIRE, [], {
  env: {
    ...process.env,
    TRAME_PROFIL: profil,
    TRAME_CACHEE: "1",
    TRAME_EXT_ETAT: "nuit-douce",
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

let barre;
async function aller(url) {
  await barre.evaluer(`(() => {
    const c = document.getElementById("couture");
    c.focus();
    c.value = ${JSON.stringify(url)};
    c.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", altKey: false, bubbles: true, cancelable: true }));
  })()`);
}

// Mesure dans la page : feuille présente, marques, et contraste de chaque élément à texte.
const MESURE = `(() => {
  const coul = (c) => { const n = String(c).match(/[\\d.]+/g); return n && n.length >= 3 ? { r: +n[0], g: +n[1], b: +n[2], a: n.length > 3 ? +n[3] : 1 } : null; };
  const lin = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); };
  const L = (c) => 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
  // Le fond réellement peint sous l'élément : les couches translucides composées sur le premier
  // fond opaque (ou le canevas : body, sinon blanc). Un voile clair à 50 % sur du sombre = du gris.
  const fond = (el) => {
    const couches = [];
    let base = null;
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      const c = coul(getComputedStyle(n).backgroundColor);
      if (!c || c.a <= 0) continue;
      if (c.a >= 0.999) { base = c; break; }
      couches.push(c);
    }
    if (!base) { const b = coul(getComputedStyle(document.body).backgroundColor); base = b && b.a >= 0.999 ? b : { r: 255, g: 255, b: 255, a: 1 }; }
    let r = base;
    for (const c of couches.reverse()) r = { r: c.r * c.a + r.r * (1 - c.a), g: c.g * c.a + r.g * (1 - c.a), b: c.b * c.a + r.b * (1 - c.a), a: 1 };
    return r;
  };
  const textes = [...document.querySelectorAll("body *")].filter((el) => !["SCRIPT","STYLE"].includes(el.tagName) && el.getClientRects().length && [...el.childNodes].some((n) => n.nodeType === 3 && n.nodeValue.trim()));
  const illisibles = [];
  for (const el of textes) {
    const a = L(coul(getComputedStyle(el).color)), b = L(fond(el));
    const r = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    if (r < 4.5) illisibles.push(el.tagName.toLowerCase() + (el.id ? "#" + el.id : "") + " « " + el.textContent.trim().slice(0, 30) + " » " + r.toFixed(1));
  }
  const marques = [...document.querySelectorAll("[data-nuit-douce-fond]")];
  return {
    // Feuille présente ET allumée (le garde-fou la coupe sur une page sombre, sans la retirer).
    feuille: [...document.querySelectorAll('style[data-trame-ext="nuit-douce"]')].some((s) => !s.disabled),
    textes: textes.length,
    illisibles,
    marques: marques.length,
    marquesSansFondDOrigine: marques.filter((el) => !el.hasAttribute("data-origine") && !el.closest("[data-origine-reel]")).map((el) => el.tagName.toLowerCase() + "." + el.className).slice(0, 10),
    fondH1: getComputedStyle(document.querySelector("h1") || document.body).color,
    jaune: document.getElementById("jaune") ? getComputedStyle(document.getElementById("jaune")).backgroundColor : null,
    // Un élément en mélange qui assombrit, posé sur un fond sombre : il devient sombre lui-même.
    melangesSurSombre: [...document.querySelectorAll("body *")].filter((el) => ["multiply", "darken", "color-burn"].includes(getComputedStyle(el).mixBlendMode) && el.getClientRects().length && L(fond(el.parentElement || el)) < 0.2).map((el) => el.tagName.toLowerCase() + "." + String(el.className).slice(0, 30)).slice(0, 8),
    fondVu: (() => { const c = fond(document.elementFromPoint(innerWidth / 2, innerHeight / 2) || document.body); return L(c).toFixed(2); })(),
  };
})()`;

async function mesurer(fin, attente = 3500) {
  await pause(attente);
  const cible = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes(fin));
  if (!cible) throw new Error(`page introuvable : ${fin}`);
  const page = await connecter(cible.webSocketDebuggerUrl);
  await page.envoyer("Runtime.enable");
  const m = await page.evaluer(MESURE);
  page.fermer();
  return m;
}

try {
  barre = await connecter((await attendreCible(PORT_CDP, "surface=barre")).webSocketDebuggerUrl);
  await barre.envoyer("Runtime.enable");
  await pause(3000);

  await aller(`${ICI}/vitrine`);
  let m = await mesurer("/vitrine");
  console.log("\nvitrine (fond sur un conteneur, cartes claires)\n  ", JSON.stringify(m));
  ok(m.feuille, "Nuit douce s'applique (page claire)");
  ok(m.fondVu < 0.1, `le fond vu au centre est sombre (luminance ${m.fondVu})`);
  ok(m.illisibles.length === 0, `tout le texte est lisible (${m.textes} éléments) ${m.illisibles.join(" | ")}`);
  ok(m.jaune === "rgb(255, 198, 41)", "le bouton jaune reste jaune");
  ok(m.marques >= 3, `conteneur et cartes assombris, la carte tardive comprise (${m.marques} marques)`);

  await aller(`${ICI}/boutique`);
  m = await mesurer("/boutique");
  console.log("\nboutique (multiply, étiquette rouge, titre en !important)\n  ", JSON.stringify(m));
  ok(m.feuille, "Nuit douce s'applique");
  ok(m.illisibles.length === 0, `tout le texte est lisible (${m.textes} éléments) ${m.illisibles.join(" | ")}`);
  ok(m.melangesSurSombre.length === 0, `aucun élément en multiply sur un fond sombre ${m.melangesSurSombre.join(" ")}`);

  // Le sélecteur du zappeur, Nuit douce allumée, sur une grande page agitée au survol.
  await aller(`${ICI}/choix`);
  await pause(3500);
  {
    const c = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.endsWith("/choix"));
    const p = await connecter(c.webSocketDebuggerUrl);
    await p.envoyer("Runtime.enable");
    // Compte les retouches de Nuit douce (attributs data-nuit-douce-*) pendant le choix.
    await p.evaluer(`(() => { window.__retouches = 0; new MutationObserver((l) => { for (const m of l) if (m.attributeName && m.attributeName.startsWith("data-nuit-douce")) window.__retouches++; })
      .observe(document.documentElement, { attributes: true, subtree: true }); return true; })()`);
    await barre.evaluer(`window.ipc.postMessage(JSON.stringify({ m: "zapChoisir" })); true`);
    await pause(800);
    for (let i = 0; i < 40; i++) {
      await p.envoyer("Input.dispatchMouseEvent", { type: "mouseMoved", x: 60 + (i * 23) % 700, y: 120 + (i % 5) * 30 });
      await pause(40);
    }
    // Un élément ajouté pendant le choix : il sera traité à la fin.
    await p.evaluer(`(() => { const d = document.createElement("div"); d.className = "carte"; d.id = "tardive"; d.textContent = "ajoutée pendant le choix"; document.getElementById("grille").prepend(d); return true; })()`);
    await pause(600);
    const pendant = await p.evaluer(`window.__retouches`);
    for (const type of ["mousePressed", "mouseReleased"]) await p.envoyer("Input.dispatchMouseEvent", { type, x: 120, y: 140, button: "left", clickCount: 1 });
    await pause(800);
    const menu = await p.evaluer(`(() => { const m = [...document.querySelectorAll("[data-trame-ui]")].find((x) => x.querySelector("button")); if (!m) return null;
      const b = m.querySelector("button"); return { boutons: [...m.querySelectorAll("button")].map((x) => x.textContent), couleur: getComputedStyle(b).color, fond: getComputedStyle(m).backgroundColor,
      retouches: [...document.querySelectorAll("[data-trame-ui], [data-trame-ui] *")].filter((e) => [...e.attributes].some((a) => a.name.startsWith("data-nuit-douce"))).length }; })()`);
    console.log("\nchoix (sélecteur du zappeur, Nuit douce allumée)\n   retouches pendant le choix :", pendant, " menu :", JSON.stringify(menu));
    ok(pendant < 50, `Nuit douce ne retraite pas la page pendant le choix (${pendant} retouches)`);
    ok(!!menu && menu.boutons.some((t) => /Masquer/.test(t)), "le clic ouvre le menu du sélecteur");
    ok(!!menu && menu.retouches === 0, "Nuit douce ne touche pas aux éléments du sélecteur");
    // « Annuler » : fin du choix, la page reprend.
    await p.evaluer(`(() => { const b = [...document.querySelectorAll("[data-trame-ui] button")].find((x) => x.textContent === "Annuler"); b && b.click(); return true; })()`);
    await pause(900);
    const apres = await p.evaluer(`({ fini: !document.documentElement.hasAttribute("data-trame-choix") && !document.querySelector("[data-trame-ui]"), tardive: document.getElementById("tardive").getAttribute("data-nuit-douce-fond") })`);
    ok(apres.fini, "« Annuler » termine le choix");
    ok(apres.tardive === "carte", `l'élément ajouté pendant le choix est traité ensuite (${apres.tardive})`);
    p.fermer();
  }

  await aller(`${ICI}/wiki`);
  m = await mesurer("/wiki");
  console.log("\nwiki (conteneurs sans fond, infobox claire)\n  ", JSON.stringify(m));
  ok(m.feuille, "Nuit douce s'applique");
  ok(m.illisibles.length === 0, `tout le texte est lisible (${m.textes} éléments) ${m.illisibles.join(" | ")}`);
  ok(m.marquesSansFondDOrigine.length === 0, `aucun fond posé sur un conteneur qui n'en avait pas ${m.marquesSansFondDOrigine.join(" ")}`);

  for (const nom of ["sombre", "sombre-conteneur"]) {
    await aller(`${ICI}/${nom}`);
    m = await mesurer(`/${nom}`);
    console.log(`\n${nom}\n  `, JSON.stringify(m));
    ok(!m.feuille && m.marques === 0, "page déjà sombre : Nuit douce se retire entièrement");
    ok(m.illisibles.length === 0, "texte lisible");
  }

  if (!SANS_RESEAU) {
    // Une vraie fiche Amazon (premier résultat d'une recherche) : carrousels en multiply.
    await aller("https://www.amazon.fr/s?k=aspirateur+balai");
    await pause(7000);
    const rech = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes("amazon.fr/s"));
    if (rech) {
      const r = await connecter(rech.webSocketDebuggerUrl);
      await r.envoyer("Runtime.enable");
      const fiche = await r.evaluer(`(() => { const x = document.querySelector("#sp-cc-rejectall-link"); if (x) x.click(); const a = document.querySelector("a[href*='/dp/']"); return a ? a.href : null; })()`);
      r.fermer();
      if (fiche) {
        await aller(fiche);
        await pause(8000);
        const f = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes("/dp/"));
        const pf = await connecter(f.webSocketDebuggerUrl);
        await pf.envoyer("Runtime.enable");
        for (let y = 1000; y <= 7000; y += 1000) {
          await pf.evaluer(`scrollTo(0, ${y}); true`);
          await pause(900);
        }
        pf.fermer();
        m = await mesurer("/dp/", 2500);
        const part = m.textes ? m.illisibles.length / m.textes : 1;
        console.log("\nvraie fiche Amazon\n  ", JSON.stringify({ ...m, illisibles: m.illisibles.slice(0, 10) }));
        console.log(`   ${m.illisibles.length} élément(s) sous 4,5 sur ${m.textes}`);
        ok(m.feuille, "Nuit douce s'applique");
        ok(part <= 0.02, `au plus 2 % de texte sous 4,5 (${(part * 100).toFixed(1)} %)`);
        ok(m.melangesSurSombre.length === 0, `aucun élément en multiply sur un fond sombre ${m.melangesSurSombre.join(" ")}`);
      } else ok(false, "fiche Amazon introuvable dans la recherche");
    } else ok(false, "recherche Amazon injoignable");

    await aller("https://fr.wikipedia.org/wiki/Marie_Curie");
    m = await mesurer("wikipedia.org/wiki/Marie_Curie", 8000);
    const part = m.textes ? m.illisibles.length / m.textes : 1;
    console.log("\nvrai Wikipédia (Marie Curie)\n  ", JSON.stringify({ ...m, illisibles: m.illisibles.slice(0, 12) }));
    console.log(`   ${m.illisibles.length} élément(s) sous 4,5 sur ${m.textes}`);
    ok(m.feuille, "Nuit douce s'applique");
    ok(m.fondVu < 0.1, `le fond vu est sombre (luminance ${m.fondVu})`);
    ok(part <= 0.02, `au plus 2 % de texte sous 4,5 (${(part * 100).toFixed(1)} %)`);

    // Le cas réel : la vitrine de Clément (fond sur `min-h-screen bg-paper`, React). Elle est
    // sombre par défaut ; Clément l'a vue en mode CLAIR (`clem-theme=light`, cookie + localStorage).
    await aller("https://clem-informatique.com/");
    m = await mesurer("clem-informatique.com", 8000);
    console.log("\nvraie vitrine, thème sombre (défaut du site)\n  ", JSON.stringify({ ...m, illisibles: m.illisibles.slice(0, 6) }));
    ok(!m.feuille && m.marques === 0, "thème sombre du site : Nuit douce se retire");

    const cible = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes("clem-informatique.com"));
    const vitrine = await connecter(cible.webSocketDebuggerUrl);
    await vitrine.envoyer("Runtime.enable");
    await vitrine.evaluer(`(() => { localStorage.setItem("clem-theme", "light"); document.cookie = "clem-theme=light; path=/"; location.reload(); return true; })()`);
    vitrine.fermer();
    m = await mesurer("clem-informatique.com", 8000);
    console.log("\nvraie vitrine, thème clair (le cas de Clément)\n  ", JSON.stringify({ ...m, illisibles: m.illisibles.slice(0, 12) }));
    ok(m.feuille, "Nuit douce s'applique");
    ok(m.fondVu < 0.1, `le fond vu est sombre (luminance ${m.fondVu})`);
    ok(m.illisibles.length === 0, `tout le texte est lisible (${m.textes} éléments) ${m.illisibles.slice(0, 8).join(" | ")}`);

    // Le bouton de thème du site, sans recharger : classe `dark` sur html (`applyTheme`).
    const basculer = async (sombre) => {
      const c = (await cibles(PORT_CDP)).find((t) => t.type === "page" && t.url.includes("clem-informatique.com"));
      const v = await connecter(c.webSocketDebuggerUrl);
      await v.envoyer("Runtime.enable");
      await v.evaluer(`document.documentElement.classList.toggle("dark", ${sombre}); true`);
      v.fermer();
    };
    await basculer(true);
    m = await mesurer("clem-informatique.com", 2500);
    console.log("\nvraie vitrine, bascule en sombre par la page\n  ", JSON.stringify({ ...m, illisibles: m.illisibles.slice(0, 6) }));
    ok(!m.feuille && m.marques === 0, "la page passe en sombre : Nuit douce se coupe d'elle-même");
    await basculer(false);
    m = await mesurer("clem-informatique.com", 2500);
    console.log("\nvraie vitrine, retour en clair par la page\n  ", JSON.stringify({ ...m, illisibles: m.illisibles.slice(0, 6) }));
    ok(m.feuille && m.fondVu < 0.1, "retour en clair : Nuit douce se rallume");
    ok(m.illisibles.length === 0, `tout le texte est lisible (${m.textes} éléments) ${m.illisibles.slice(0, 8).join(" | ")}`);
  }
} finally {
  tuer();
  serveur.close();
  await pause(800);
  try {
    rmSync(profil, { recursive: true, force: true });
  } catch {
    /* profil encore verrouille */
  }
}
console.log(echecs ? `\n${echecs} échec(s)` : "\ntout est bon");
process.exit(echecs ? 1 : 0);
