#!/usr/bin/env node
/**
 * Cartes LinkedIn de Trame (1080 × 1350, portrait) à partir des captures de
 * `outils/captures-linkedin.mjs` : chaque fenêtre est recomposée (rail, barre, pages, volet, à leur
 * place réelle), posée sur une carte avec un titre, puis rendue par Chrome sans tête en PNG, et
 * l'ensemble en PDF (carrousel « document » de LinkedIn).
 *
 * Usage : node docs/linkedin/assembler.mjs   (EDGE = chemin de chrome.exe si besoin)
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ICI = path.dirname(fileURLToPath(import.meta.url));
const CAPTURES = path.join(ICI, "captures");
const SORTIE = path.join(ICI, "cartes");
fs.mkdirSync(SORTIE, { recursive: true });
const CHROME = process.env.EDGE || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const LOGO = pathToFileURL(path.join(ICI, "..", "..", "ressources", "icones", "trame-256.png")).href;

/** La fenêtre recomposée, en HTML, à la largeur `largeur`. */
function fenetre(nom, largeur) {
  const d = JSON.parse(fs.readFileSync(path.join(CAPTURES, nom, "vue.json"), "utf8"));
  const ox = d.rail.x, oy = d.rail.y;
  const L = d.rail.l + d.barre.l, H = d.rail.h;
  const img = (p) => `<img src="${pathToFileURL(path.join(CAPTURES, nom, p.fichier)).href}" style="left:${p.x - ox}px;top:${p.y - oy}px;width:${p.l}px;height:${p.h}px">`;
  const morceaux = [d.rail, d.barre, ...d.pages, ...(d.volet ? [d.volet] : [])].map(img).join("");
  const e = largeur / L;
  return `<div class="cadre" style="width:${largeur}px;height:${Math.round(H * e)}px"><div class="fenetre" style="width:${L}px;height:${H}px;transform:scale(${e})">${morceaux}</div></div>`;
}
/** Une page seule (les Réglages), sans rail ni barre : plus lisible. */
function pageSeule(nom, largeur) {
  const d = JSON.parse(fs.readFileSync(path.join(CAPTURES, nom, "vue.json"), "utf8"));
  const p = d.pages[0];
  return `<div class="cadre" style="width:${largeur}px;height:${Math.round(p.h * largeur / p.l)}px"><img src="${pathToFileURL(path.join(CAPTURES, nom, p.fichier)).href}" style="width:100%;height:100%;display:block"></div>`;
}
/** Le haut du volet, agrandi : il est trop petit dans la fenêtre entière. */
function loupeVolet(nom, largeur, hautVolet) {
  const d = JSON.parse(fs.readFileSync(path.join(CAPTURES, nom, "vue.json"), "utf8"));
  const e = largeur / d.volet.l;
  return `<div class="cadre loupe" style="width:${largeur}px;height:${Math.round(hautVolet * e)}px"><img src="${pathToFileURL(path.join(CAPTURES, nom, "volet.png")).href}" style="width:${largeur}px;display:block"></div>`;
}
/** Le rail seul, en grand. */
function rail(nom, hauteur) {
  const d = JSON.parse(fs.readFileSync(path.join(CAPTURES, nom, "vue.json"), "utf8"));
  const e = hauteur / d.rail.h;
  return `<div class="cadre rail" style="width:${Math.round(d.rail.l * e)}px;height:${hauteur}px"><img src="${pathToFileURL(path.join(CAPTURES, nom, "rail.png")).href}" style="width:100%;height:100%"></div>`;
}

const CARTES = [
  {
    nom: "01-couverture",
    html: `<div class="marque"><img src="${LOGO}"><span>TRAME</span></div>
      <h1>J'ai écrit mon propre navigateur.</h1>
      <p class="sous">Des onglets rangés par sujet, le pistage freiné, et rien qui se perd quand ça plante.</p>
      ${fenetre("1-ensemble", 960)}
      <p class="pied">Windows · Rust + WebView2 · gratuit &nbsp;→</p>`,
  },
  {
    nom: "02-fils",
    html: `<p class="num">1 / 5</p><h2>Des fils, pas une rangée d'onglets.</h2>
      <div class="deux">${rail("1-ensemble", 900)}
        <ul>
          <li><b>Un fil par sujet</b>Le voyage, le travail, les cadeaux : chacun à sa place.</li>
          <li><b>Les onglets qu'on ne regarde pas s'endorment</b>Ils ne coûtent plus de mémoire, et reviennent d'un clic.</li>
          <li><b>Un fil se scelle en capsule</b>On le range, et on le rouvre plus tard tel quel.</li>
        </ul></div>`,
  },
  {
    nom: "03-cote-a-cote",
    html: `<p class="num">2 / 5</p><h2>Deux pages côte à côte, dans la même fenêtre.</h2>
      <p class="sous">Comparer, recopier, lire en prenant des notes : la séparation se fait glisser, le défilement peut se lier.</p>
      ${fenetre("2-cote-a-cote", 960)}`,
  },
  {
    nom: "04-masquer",
    html: `<p class="num">3 / 5</p><h2>Ce qui gêne disparaît, en un clic.</h2>
      <p class="sous">« Choisir un élément dans la page », un clic, et le bloc est masqué sur ce site. Chaque règle garde un nom clair et une vignette : on la retrouve, on la coupe, on l'annule.</p>
      <div class="pile">${fenetre("3-masquer", 960)}${loupeVolet("3-masquer", 520, 290)}</div>`,
  },
  {
    nom: "05-sauvegarde",
    html: `<p class="num">4 / 5</p><h2>Une sauvegarde qui n'oublie rien d'utile.</h2>
      <p class="sous">Fils, favoris, réglages, la liste des extensions… et leurs réglages (gestionnaire de mots de passe compris), chiffrés par un mot de passe que Trame ne garde pas. On restaure à la carte.</p>
      ${pageSeule("4-sauvegarde", 960)}`,
  },
  {
    nom: "06-depannage",
    html: `<p class="num">5 / 5</p><h2>Et quand ça plante ?</h2>
      <p class="sous">Deux démarrages ratés : Trame redémarre tout seul sans les extensions et montre la fautive. « Réparer » vide les caches sans toucher à vos onglets ni à vos connexions.</p>
      ${pageSeule("5-depannage", 960)}`,
  },
  {
    nom: "07-fin",
    html: `<div class="marque grande"><img src="${LOGO}"><span>TRAME</span></div>
      <h2 class="centre">Un navigateur fait à la main,<br>testé au quotidien.</h2>
      <ul class="liste-fin">
        <li>Écrit en <b>Rust</b>, sur le moteur <b>WebView2</b> de Windows</li>
        <li>Les <b>extensions Chrome</b> (Bitwarden…) fonctionnent</li>
        <li><b>VPN intégré</b> (WireGuard ou OpenVPN, avec votre abonnement)</li>
        <li>Notice intégrée (F1), mises à jour signées et automatiques</li>
      </ul>
      <p class="lien">github.com/Domoteek/Trame-Navigateur-Rust</p>`,
  },
];

const CSS = `
  @page { size: 1080px 1350px; margin: 0; }
  * { box-sizing: border-box; }
  html, body { margin: 0; }
  body { font-family: "Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif; color: #e9eefa; }
  .carte { width: 1080px; height: 1350px; padding: 72px 60px 56px; position: relative; overflow: hidden;
    background: radial-gradient(900px 600px at 85% -10%, rgba(96,165,250,.22), transparent 60%),
                radial-gradient(700px 500px at -10% 110%, rgba(45,212,191,.14), transparent 60%), #080b11;
    display: flex; flex-direction: column; page-break-after: always; break-after: page; }
  .marque { display: flex; align-items: center; gap: 14px; font-weight: 700; letter-spacing: .32em; font-size: 22px; color: #cfe0ff; margin-bottom: 34px; }
  .marque img { width: 52px; height: 52px; }
  .marque.grande { justify-content: center; font-size: 30px; margin: 80px 0 40px; }
  .marque.grande img { width: 96px; height: 96px; }
  h1 { font-size: 70px; line-height: 1.05; margin: 0 0 20px; letter-spacing: -.02em; }
  h2 { font-size: 56px; line-height: 1.08; margin: 0 0 18px; letter-spacing: -.015em; }
  h2.centre { text-align: center; margin-bottom: 40px; }
  .num { font-size: 22px; color: #60a5fa; font-weight: 600; letter-spacing: .12em; margin: 0 0 14px; }
  .sous { font-size: 27px; line-height: 1.42; color: #b7c3d9; margin: 0 0 36px; }
  .cadre { border-radius: 14px; overflow: hidden; box-shadow: 0 30px 80px rgba(0,0,0,.6), 0 0 0 1px rgba(255,255,255,.08); flex: none; background: #0d1016; }
  .cadre.rail { border-radius: 18px; }
  .carte > .cadre, .carte > .pile, .carte > .deux { margin-top: auto; margin-bottom: auto; }
  .pile { position: relative; }
  .pile .loupe { position: absolute; right: -14px; bottom: -150px; border: 2px solid rgba(96,165,250,.7); box-shadow: 0 24px 70px rgba(0,0,0,.75); }
  .fenetre { position: relative; transform-origin: 0 0; }
  .fenetre img { position: absolute; display: block; }
  .deux { display: flex; gap: 44px; align-items: flex-start; margin-top: 18px; }
  .deux ul { list-style: none; padding: 0; margin: 40px 0 0; font-size: 29px; line-height: 1.4; color: #b7c3d9; }
  .deux li { margin-bottom: 40px; padding-left: 26px; border-left: 4px solid #60a5fa; }
  .deux li b { color: #e9eefa; display: block; margin-bottom: 8px; }
  .pied { margin-top: auto; font-size: 26px; color: #8fb6f5; font-weight: 600; }
  .liste-fin { list-style: none; padding: 0; margin: 0 auto; font-size: 31px; line-height: 1.45; color: #b7c3d9; width: 860px; }
  .liste-fin li { padding: 16px 0 16px 46px; position: relative; border-bottom: 1px solid rgba(255,255,255,.07); }
  .liste-fin li::before { content: ""; position: absolute; left: 6px; top: 31px; width: 16px; height: 16px; border-radius: 50%; background: #60a5fa; }
  .liste-fin b { color: #e9eefa; }
  .lien { margin-top: auto; text-align: center; font-size: 30px; color: #8fb6f5; font-weight: 600; }
`;

const page = (corps) => `<!doctype html><html lang="fr"><head><meta charset="utf-8"><style>${CSS}</style></head><body>${corps}</body></html>`;
const rendre = (html, png) => {
  const f = path.join(SORTIE, path.basename(png, ".png") + ".html");
  fs.writeFileSync(f, html);
  execFileSync(CHROME, ["--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
    "--window-size=1080,1350", "--allow-file-access-from-files", `--screenshot=${png}`, pathToFileURL(f).href], { stdio: "ignore" });
  fs.rmSync(f);
};

for (const c of CARTES) {
  rendre(page(`<div class="carte">${c.html}</div>`), path.join(SORTIE, `${c.nom}.png`));
  console.log(`  ${c.nom}.png`);
}
// Les fenêtres seules, pour la page d'accueil du dépôt (README) : taille réelle, fond sombre.
const README = path.join(ICI, "..", "captures");
for (const [vue, nom] of [["1-ensemble", "trame-ensemble.png"], ["2-cote-a-cote", "trame-cote-a-cote.png"], ["3-masquer", "trame-masquer.png"]]) {
  const d = JSON.parse(fs.readFileSync(path.join(CAPTURES, vue, "vue.json"), "utf8"));
  const L = d.rail.l + d.barre.l, H = d.rail.h;
  const f = path.join(SORTIE, `${vue}-seule.html`);
  fs.writeFileSync(f, page(`<div style="width:${L + 80}px;height:${H + 80}px;padding:40px;background:#080b11">${fenetre(vue, L)}</div>`));
  execFileSync(CHROME, ["--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1",
    `--window-size=${L + 80},${H + 80}`, "--allow-file-access-from-files", `--screenshot=${path.join(README, nom)}`, pathToFileURL(f).href], { stdio: "ignore" });
  fs.rmSync(f);
  console.log(`  docs/captures/${nom}`);
}
// Le carrousel : toutes les cartes dans un PDF (LinkedIn → « Document »).
const tout = path.join(SORTIE, "carrousel.html");
fs.writeFileSync(tout, page(CARTES.map((c) => `<div class="carte">${c.html}</div>`).join("")));
execFileSync(CHROME, ["--headless=new", "--disable-gpu", "--allow-file-access-from-files", "--no-pdf-header-footer",
  `--print-to-pdf=${path.join(SORTIE, "Trame-carrousel.pdf")}`, pathToFileURL(tout).href], { stdio: "ignore" });
fs.rmSync(tout);
console.log("  Trame-carrousel.pdf");
