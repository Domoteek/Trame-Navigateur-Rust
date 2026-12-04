/* Maquette à taille réelle du rail : trois traitements des mêmes données.
 *
 * Les données viennent de la session réelle (`%LOCALAPPDATA%\Trame\session.json`) : mêmes fils,
 * mêmes noms, mêmes onglets, mêmes favicons. Les trois colonnes font exactement la largeur du
 * rail déplié (`shell::RAIL_DEPLIE` = 292 px logiques), et reprennent les mesures de
 * `ui/chrome.css` (carte 9 px de marge, tête 9/10 px de remplissage, ligne de 32 px,
 * pastille de 16 px, titre de 12 px, domaine de 10 px).
 *
 *   node outils/faire-maquette-rail.mjs            -> docs/maquettes/rail-fils.html
 *
 * Le palier de vitalité est ESTIMÉ d'après la date du dernier affichage (la vitalité réelle se
 * calcule en direct dans l'application, elle n'est pas relisible dans le fichier de session) :
 * c'est écrit dans la maquette, pour ne pas faire passer une estimation pour une mesure.
 */
import fs from "node:fs";
import path from "node:path";

const ici = path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"));
const racine = path.resolve(ici, "..");
const session = path.join(
  process.env.LOCALAPPDATA || path.join(process.env.USERPROFILE || "", "AppData", "Local"),
  "Trame",
  "session.json",
);

const s = JSON.parse(fs.readFileSync(session, "utf8"));

const domaine = (url) => {
  try {
    const h = new URL(url).hostname;
    return h || "";
  } catch {
    return url && url.startsWith("trame:") ? "page interne" : "";
  }
};

/* Palier estimé : ancré ou vu il y a moins d'une heure -> vif ; moins d'un jour -> tiède ;
   moins d'une semaine -> froid ; au-delà -> dormant. */
const palier = (o) => {
  if (o.ancre) return "vif";
  const age = Date.now() - (o.dernier_focus || 0);
  if (age < 3600e3) return "vif";
  if (age < 24 * 3600e3) return "tiede";
  if (age < 7 * 864e5) return "froid";
  return "dormant";
};

const parFil = new Map();
for (const o of s.onglets) {
  if (!parFil.has(o.fil)) parFil.set(o.fil, []);
  parFil.get(o.fil).push(o);
}

const donnees = s.fils
  .map((f) => ({
    nom: f.nom,
    auto: !!f.auto_nom,
    onglets: (parFil.get(f.id) || []).map((o) => ({
      t: o.titre || o.url,
      d: domaine(o.url),
      u: o.url,
      f: o.favicon && /^https?:|^data:/.test(o.favicon) ? o.favicon : null,
      p: palier(o),
      a: o.id === s.actif,
    })),
  }))
  .filter((f) => f.onglets.length);

const total = donnees.reduce((n, f) => n + f.onglets.length, 0);
const compteur = {};
for (const f of donnees) for (const o of f.onglets) compteur[o.u] = (compteur[o.u] || 0) + 1;
const adressesDouble = Object.values(compteur).filter((n) => n > 1).length;
const enDouble = Object.values(compteur).filter((n) => n > 1).reduce((s, n) => s + n, 0);
const date = new Date().toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" });

const html = `<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="utf-8">
<title>Trame — trois traitements du rail</title>
<style>
  /* Palette et mesures reprises de ui/chrome.css (thème « Défaut »). */
  :root {
    --fond: #080b11; --fond-2: #0b0f17; --surface: #101521; --surface-2: #151c2a;
    --surface-3: #1b2434; --surface-4: color-mix(in srgb, #1b2434 88%, #ffffff);
    --bord: rgba(255, 255, 255, 0.07); --bord-fort: rgba(255, 255, 255, 0.14);
    --texte: #e9eefa; --texte-2: #97a4bb; --texte-3: #616e85;
    --vif: #5eead4; --tiede: #fbbf24; --froid: #7c8aa3; --dormant: #8b7cf6;
    --accent: #60a5fa; --accent-rgb: 96, 165, 250; --accent-2: #a78bfa;
    --r: 12px; --r-s: 9px;
    --rail: 292px;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0; padding: 26px 30px 60px;
    background: #05070c; color: var(--texte);
    font-family: "Segoe UI Variable Text", "Segoe UI", Inter, system-ui, sans-serif;
    font-size: 13px;
  }
  h1 { font-size: 17px; font-weight: 650; margin: 0 0 6px; letter-spacing: -0.01em; }
  .chapeau { color: var(--texte-2); font-size: 12.5px; line-height: 1.55; max-width: 1000px; margin: 0 0 22px; }
  .chapeau b { color: var(--texte); font-weight: 600; }
  .planche { display: flex; gap: 26px; align-items: flex-start; flex-wrap: wrap; }
  .poste { width: var(--rail); flex: 0 0 auto; }
  .poste h2 {
    font-size: 12px; font-weight: 650; letter-spacing: 0.02em; text-transform: uppercase;
    color: var(--texte-2); margin: 0 0 3px; height: 18px;
  }
  .poste .dit { font-size: 11px; color: var(--texte-3); margin: 0 0 9px; line-height: 1.4; height: 46px; }
  .cadre {
    width: var(--rail); height: 900px; overflow: hidden;
    border: 1px solid var(--bord-fort); border-radius: 14px;
    background: linear-gradient(180deg, var(--fond-2), var(--fond));
  }
  .mesure { font-size: 11px; color: var(--texte-2); margin: 9px 0 0; font-variant-numeric: tabular-nums; }
  .mesure b { color: var(--texte); font-weight: 600; }
  .gain { color: var(--vif); }

  /* --- le rail, calqué sur chrome.css --- */
  .simili-tete {
    display: flex; align-items: center; gap: 6px; height: 52px; padding: 0 12px 0 14px;
    color: var(--texte-3); font-size: 10.5px; letter-spacing: 0.04em; text-transform: uppercase;
    border-bottom: 1px solid var(--bord);
  }
  .simili-tete .pt { width: 22px; height: 22px; border-radius: 6px; background: var(--surface-3); }
  .fils { padding: 8px 0 10px; }
  .fil {
    position: relative; margin: 0 9px 9px; border: 1px solid var(--bord); border-radius: var(--r);
    background: linear-gradient(180deg, rgba(255,255,255,0.035), rgba(255,255,255,0.012));
  }
  .fil-tete {
    display: flex; align-items: center; gap: 7px; padding: 9px 9px 8px 10px;
  }
  .chev { width: 18px; height: 18px; display: grid; place-items: center; color: #8b99af; flex: 0 0 auto; }
  .chev svg { width: 14px; height: 14px; }
  .fil.replie .chev { transform: rotate(-90deg); }
  .fil-nom {
    flex: 1; min-width: 0; font-size: 12px; font-weight: 600; color: #cfd9ea;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .fil-nom.humain::after { content: " ✎"; color: var(--texte-3); font-weight: 400; }
  .fil-compte {
    font-size: 10.5px; color: var(--texte-3); font-variant-numeric: tabular-nums;
    padding: 1px 6px; border-radius: 20px; background: rgba(255,255,255,0.05); flex: 0 0 auto;
  }
  .fil-outils { display: flex; gap: 2px; opacity: 0.5; flex: 0 0 auto; }
  .fil-outils span { width: 22px; height: 22px; display: grid; place-items: center; color: #9fb0c9; }
  .fil-outils svg { width: 13px; height: 13px; }
  .fil-onglets { position: relative; padding: 1px 4px 6px 28px; }
  .fil-onglets::before {
    content: ""; position: absolute; left: 18.5px; top: 0; bottom: 10px; width: 1px;
    background: linear-gradient(180deg, rgba(94,234,212,0.45), rgba(var(--accent-rgb),0.18) 60%, rgba(var(--accent-rgb),0));
  }
  .onglet {
    position: relative; display: flex; align-items: center; gap: 8px; height: 32px;
    padding: 0 6px 0 7px; border-radius: var(--r-s); cursor: pointer;
  }
  .onglet:hover { background: rgba(255,255,255,0.055); }
  .onglet.actif {
    background: linear-gradient(90deg, rgba(var(--accent-rgb),0.20), rgba(var(--accent-rgb),0.05));
    box-shadow: inset 0 0 0 1px rgba(var(--accent-rgb),0.28);
  }
  .noeud {
    position: absolute; left: -11.5px; top: 50%; width: 5px; height: 5px; margin-top: -2.5px;
    border-radius: 50%; background: var(--froid); box-shadow: 0 0 0 2px var(--fond-2);
  }
  .onglet[data-palier="vif"] .noeud { background: var(--vif); box-shadow: 0 0 0 2px var(--fond-2), 0 0 8px rgba(94,234,212,0.8); }
  .onglet[data-palier="tiede"] .noeud { background: var(--tiede); }
  .onglet[data-palier="froid"] .noeud { background: var(--froid); }
  .onglet[data-palier="dormant"] .noeud { background: var(--dormant); opacity: 0.6; }
  .pastille {
    flex: 0 0 auto; width: 16px; height: 16px; border-radius: 5px; display: grid; place-items: center;
    font-size: 9px; font-weight: 700; color: #9fb0c9; overflow: hidden;
    background: linear-gradient(135deg, var(--surface-4), var(--surface-2));
  }
  .pastille img { width: 16px; height: 16px; border-radius: 5px; object-fit: contain; }
  .texte { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .titre {
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    font-size: 12px; color: #d7e0f0; line-height: 1.25;
  }
  .domaine { font-size: 10px; color: var(--texte-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .marques { display: flex; gap: 3px; flex: 0 0 auto; align-items: center; }
  .marque-mini {
    font-size: 9px; padding: 0 4px; height: 14px; border-radius: 4px; display: grid; place-items: center;
    color: var(--texte-2); background: rgba(255,255,255,0.06);
  }
  /* La même adresse déjà ouverte ailleurs : un compte, pas une alarme. */
  .marque-mini.double { color: var(--tiede); background: rgba(251,191,36,0.12); font-variant-numeric: tabular-nums; }
  .fermer { flex: 0 0 auto; width: 20px; height: 20px; display: grid; place-items: center; color: transparent; }
  .onglet:hover .fermer { color: #8b99af; }
  .fermer svg { width: 13px; height: 13px; }

  /* --- variante B et C : la tuile du site --- */
  .tuile { width: 20px; height: 20px; border-radius: 6px; font-size: 9.5px; letter-spacing: 0.01em; }
  .tuile img { width: 20px; height: 20px; border-radius: 6px; }
  .tuile.lettre { color: #08111a; font-weight: 800; }

  /* --- fil d'un seul onglet : une ligne, pas une carte. La chaîne reste, courte, pour que la
     ligne se lise comme un fil d'un seul onglet et non comme la fin du fil précédent. --- */
  .seul {
    position: relative; margin: 0 9px 6px; padding-left: 28px; border-radius: var(--r-s);
  }
  .seul::before {
    content: ""; position: absolute; left: 19px; top: 7px; height: 19px; width: 1px;
    background: linear-gradient(180deg, rgba(94,234,212,0.45), rgba(var(--accent-rgb),0.10));
  }
  .seul .onglet { height: 32px; padding-left: 7px; }

  /* --- fil replié d'office (variante C) --- */
  .fil.froid .fil-nom { color: #93a0b8; }
  .fil.froid .fil-tete { border-radius: var(--r); }
  .indice { font-size: 10px; color: var(--texte-3); }

  .pied {
    display: flex; align-items: center; gap: 8px; height: 44px; padding: 0 12px;
    border-top: 1px solid var(--bord); color: var(--texte-2); font-size: 11.5px;
  }
  .pied .rond {
    width: 26px; height: 26px; border-radius: 8px; display: grid; place-items: center;
    background: rgba(255,255,255,0.05); color: #9fb0c9;
  }
  .pied .rnd-revue {
    margin-left: auto; padding: 0 9px; height: 24px; border-radius: 7px; display: grid; place-items: center;
    background: rgba(94,234,212,0.14); color: var(--vif); font-size: 11px; font-weight: 600;
  }
</style>
</head>
<body>
<h1>Trame — le rail, trois traitements des mêmes données</h1>
<p class="chapeau">
  Ta session réelle du <b>${date}</b> : <b>${total} onglets</b>, <b>${donnees.length} fils</b>.
  Chaque colonne fait la largeur exacte du rail déplié (<b>292 px</b>, <code>shell::RAIL_DEPLIE</code>)
  et reprend les mesures de <code>ui/chrome.css</code>. Les noms, les titres et les favicons sont les
  tiens ; le palier de vitalité est <b>estimé</b> d'après la date du dernier affichage (la vraie
  vitalité se calcule en direct, elle n'est pas relisible dans le fichier de session).
  La hauteur sous chaque colonne est la <b>hauteur de contenu mesurée</b> pour 900 px visibles.
  <br><b>Un fait que la maquette a sorti :</b> ${enDouble} de tes ${total} onglets ouvrent une adresse
  <b>déjà ouverte</b> dans un autre — ${adressesDouble} adresses en double (3× AliExpress, 3× jlcpcb,
  3× une page GitHub, 2× les réglages de Home Assistant). La colonne C les compte d'un « ×N » ;
  le compte porte sur l'adresse exacte, il monterait encore une fois les paramètres de pistage retirés.
</p>
<div class="planche" id="planche"></div>
<script>
const DONNEES = __DONNEES__;

/* Une couleur stable par site : le même domaine donne toujours la même teinte. */
const TEINTES = ["#60a5fa", "#f472b6", "#34d399", "#fbbf24", "#a78bfa", "#22d3ee",
                 "#fb923c", "#e879f9", "#4ade80", "#f87171", "#38bdf8", "#c084fc"];
function teinte(d) {
  let h = 0;
  for (let i = 0; i < d.length; i++) h = (h * 31 + d.charCodeAt(i)) >>> 0;
  return TEINTES[h % TEINTES.length];
}
function lettres(o) {
  const nu = o.d.replace(/^www\\./, "").split(".");
  let base = nu.length > 1 ? nu[nu.length - 2] : nu[0] || "";
  // Une adresse IP (« 192.168.1.11 ») ne donne pas deux lettres utiles : on prend le titre.
  if (!/[a-z\\u00c0-\\u00ff]/i.test(base)) base = (o.t || "?").replace(/[^A-Za-z\\u00c0-\\u00ff]/g, "");
  return (base.slice(0, 2) || "?").toUpperCase();
}
/* Le nom du fil redit-il déjà le domaine ? (« Espace Ovhcloud » et « ovhcloud.com »). */
function redit(nom, d) {
  const nu = d.replace(/^www\\./, "").toLowerCase().split(".");
  const base = (nu.length > 1 ? nu[nu.length - 2] : nu[0] || "").toLowerCase();
  const n = nom.toLowerCase().replace(/[^a-z0-9]/g, "");
  return base.length >= 3 && n.includes(base.slice(0, Math.min(base.length, 6)));
}
function domaineUnique(f) {
  const vus = new Set(f.onglets.map((o) => o.d).filter((d) => d && d !== "page interne"));
  return vus.size === 1 ? [...vus][0] : null;
}
function tousFroids(f) {
  return f.onglets.every((o) => o.p === "froid" || o.p === "dormant");
}
/* Combien de fois la même adresse est ouverte : 7 adresses en double, 17 onglets sur 76. */
const OCCURRENCES = {};
for (const f of DONNEES) for (const o of f.onglets) OCCURRENCES[o.u] = (OCCURRENCES[o.u] || 0) + 1;
const EN_DOUBLE = Object.values(OCCURRENCES).filter((n) => n > 1).reduce((s, n) => s + n, 0);

const svg = {
  chev: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 9l6 6 6-6"/></svg>',
  x: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1"><path d="M6 6l12 12M18 6L6 18"/></svg>',
  capsule: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="7" width="18" height="10" rx="5"/><path d="M9 7v10"/></svg>',
  fermerFil: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M4 7h16M9 7V5h6v2M7 7l1 13h8l1-13"/></svg>',
};

function el(tag, cls, txt) {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (txt != null) n.textContent = txt;
  return n;
}
function pastille(o, tuile) {
  const p = el("span", "pastille" + (tuile ? " tuile" : ""));
  const avecImage = () => {
    const img = document.createElement("img");
    img.src = o.f;
    img.alt = "";
    img.onerror = () => {
      img.remove();
      p.classList.add("lettre");
      if (tuile) p.style.background = teinte(o.d);
      p.textContent = tuile ? lettres(o) : (o.t || "?").slice(0, 1).toUpperCase();
    };
    p.appendChild(img);
  };
  if (o.f) avecImage();
  else {
    p.classList.add("lettre");
    if (tuile) p.style.background = teinte(o.d);
    p.textContent = tuile ? lettres(o) : (o.t || "?").slice(0, 1).toUpperCase();
  }
  return p;
}
function ligne(o, options) {
  const tuile = options.tuile;
  const d = el("div", "onglet" + (o.a ? " actif" : ""));
  d.dataset.palier = o.p;
  d.appendChild(el("span", "noeud"));
  d.appendChild(pastille(o, tuile));
  const t = el("span", "texte");
  t.appendChild(el("span", "titre", o.t));
  if (!options.cacherDomaine) t.appendChild(el("span", "domaine", o.d || "page interne"));
  d.appendChild(t);
  if (options.dupes && OCCURRENCES[o.u] > 1) {
    const m = el("span", "marques");
    const b = el("span", "marque-mini double", "×" + OCCURRENCES[o.u]);
    b.title = "La même adresse est ouverte " + OCCURRENCES[o.u] + " fois";
    m.appendChild(b);
    d.appendChild(m);
  }
  d.appendChild(el("span", "fermer")).innerHTML = svg.x;
  return d;
}
function tete(f, nom, nb, replie, indice) {
  const h = el("div", "fil-tete");
  const c = el("span", "chev");
  c.innerHTML = svg.chev;
  h.appendChild(c);
  h.appendChild(el("span", "fil-nom" + (f.auto ? "" : " humain"), nom));
  if (indice) h.appendChild(el("span", "indice", indice));
  h.appendChild(el("span", "fil-compte", String(nb)));
  const o = el("span", "fil-outils");
  o.appendChild(el("span", "", null)).innerHTML = svg.capsule;
  o.appendChild(el("span", "", null)).innerHTML = svg.fermerFil;
  h.appendChild(o);
  return h;
}

/* --- A : le rail d'aujourd'hui, tel quel --- */
function rendreA(racine) {
  for (const f of DONNEES) {
    const carte = el("div", "fil");
    carte.appendChild(tete(f, f.nom, f.onglets.length, false));
    const z = el("div", "fil-onglets");
    f.onglets.forEach((o, i) => z.appendChild(ligne(o, { tuile: false })));
    carte.appendChild(z);
    racine.appendChild(carte);
  }
}
/* --- B : tuile du site, et pas de bandeau quand il n'y a qu'un onglet --- */
/* Le nom d'un fil, en variante C. Trois cas, et un seul est automatique :
   - un nom choisi à la main est intouchable (un ✎ le dit) ;
   - un fil d'un seul site prend le nom de ce site (« github.com ») ;
   - un fil de plusieurs sites garde son nom automatique, et l'hétérogénéité se voit (« 4 sites »). */
function nomDeFil(f, avecC) {
  if (!avecC || !f.auto) return { nom: f.nom, indice: "" };
  const unique = domaineUnique(f);
  if (unique) return { nom: unique, indice: "" };
  const sites = new Set(f.onglets.map((o) => o.d).filter((d) => d && d !== "page interne"));
  return { nom: f.nom, indice: sites.size + " sites" };
}
function rendreB(racine, avecC) {
  for (const f of DONNEES) {
    const unique = domaineUnique(f);
    const { nom, indice } = nomDeFil(f, avecC);
    const garderNom = !f.auto;                       // un fil renommé à la main garde sa tête
    const replier = avecC && tousFroids(f) && f.onglets.length > 2;
    const sansTete = f.onglets.length === 1 && !garderNom;
    if (sansTete) {
      const seul = el("div", "seul");
      seul.appendChild(ligne(f.onglets[0], { tuile: true, dupes: avecC, cacherDomaine: redit(f.nom, f.onglets[0].d) }));
      racine.appendChild(seul);
      continue;
    }
    const carte = el("div", "fil" + (replier ? " froid replie" : ""));
    carte.appendChild(tete(f, nom, f.onglets.length, replier, replier ? "❄" : indice));
    if (!replier) {
      const z = el("div", "fil-onglets");
      for (const o of f.onglets) {
        z.appendChild(ligne(o, { tuile: true, dupes: avecC, cacherDomaine: redit(nom, o.d) || (unique && nom === unique) }));
      }
      carte.appendChild(z);
    }
    racine.appendChild(carte);
  }
}

const pied = (nombreRevue) => {
  const p = el("div", "pied");
  p.appendChild(el("span", "rond")).textContent = "◐";
  p.appendChild(el("span", "", "Veille"));
  p.appendChild(el("span", "rond")).textContent = "▤";
  p.appendChild(el("span", "", "Capsules"));
  if (nombreRevue) p.appendChild(el("span", "rnd-revue", "Revue " + nombreRevue));
  return p;
};

const COLONNES = [
  { titre: "A · aujourd'hui", dit: "32 cartes, 16 px de pastille, le domaine redit sous chaque titre.", rendre: rendreA, revue: 0 },
  { titre: "B · la tuile du site", dit: "20 px teintés par site ; un fil de 1 onglet perd sa carte et son bandeau.", rendre: (r) => rendreB(r, false), revue: 0 },
  { titre: "C · tout", dit: "B, plus le nom par domaine, les fils entièrement froids repliés et les adresses déjà ouvertes comptées.", rendre: (r) => rendreB(r, true), revue: null },
];

const planche = document.getElementById("planche");
for (const col of COLONNES) {
  const p = el("section", "poste");
  p.appendChild(el("h2", "", col.titre));
  p.appendChild(el("p", "dit", col.dit));
  const cadre = el("div", "cadre");
  const t = el("div", "simili-tete");
  t.appendChild(el("span", "pt"));
  t.appendChild(el("span", "", "logo · accès rapides · +"));
  cadre.appendChild(t);
  const fils = el("div", "fils");
  col.rendre(fils);
  cadre.appendChild(fils);
  const nbFroids = DONNEES.reduce((n, f) => n + f.onglets.filter((o) => o.p === "froid" || o.p === "dormant").length, 0);
  cadre.appendChild(pied(col.revue === null ? nbFroids : 0));
  p.appendChild(cadre);
  const m = el("p", "mesure");
  p.appendChild(m);
  planche.appendChild(p);
  requestAnimationFrame(() => {
    // hauteur de contenu réelle (le cadre fait 900 px, il ne défile pas)
    const h = Math.round(fils.getBoundingClientRect().height + 52 + 44);
    m.innerHTML = "<b>" + h + " px</b> de contenu · " + (h / 900).toFixed(1).replace(".", ",") + " écran(s) de 900 px";
  });
}
</script>
</body>
</html>
`;

const sortie = path.join(racine, "docs", "maquettes", "rail-fils.html");
fs.mkdirSync(path.dirname(sortie), { recursive: true });
fs.writeFileSync(sortie, html.replace("__DONNEES__", JSON.stringify(donnees)), "utf8");
console.log(`${donnees.length} fils, ${total} onglets -> ${sortie}`);
