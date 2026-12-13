/* Trame — logique des surfaces d'interface (rail + barre).
   Regle de securite : aucun titre d'onglet ni URL n'est insere via innerHTML.
   Un titre de page est une chaine hostile : `<img onerror=...>` s'executerait dans
   l'origine de l'interface, qui a le droit de commander le navigateur. Tout passe par
   textContent.

   SIX FICHIERS, CHARGES DANS CET ORDRE par chrome.html (decoupage du 2026-12-12, plan n°2,
   point 5 — le fichier unique faisait 3 600 lignes) : chrome.js (outils, API de l'hote,
   barre de la fenetre), chrome-rail.js, chrome-rail-volet.js, chrome-barre.js,
   chrome-menus.js, chrome-depart.js. Ce sont des scripts classiques : leurs noms de premier
   niveau sont partages. Un nom ne doit donc etre declare qu'une fois en tout (sinon
   « Identifier has already been declared » et le fichier entier ne s'execute pas), et seul
   chrome-depart.js lance quelque chose au chargement.

   L'HOTE S'APPELLE `versHote`, JAMAIS `ipc` : wry definit `window.ipc` en propriete NON
   configurable. Un `const ipc` de premier niveau jette « Uncaught SyntaxError: Identifier
   'ipc' has already been declared » et TOUT le script ne s'execute pas — ecran noir, sans
   erreur visible (mesure du 2026-11-20 ; c'est pourquoi tout vivait jusque-la dans une
   seule fonction). */

  const params = new URLSearchParams(location.search);
const surface = params.get("surface") === "barre" ? "barre" : "rail";
const versHote = (o) => {
  try {
    window.ipc.postMessage(JSON.stringify(o));
  } catch (e) {
    /* pas d'IPC : l'interface reste utilisable en lecture */
  }
};

let etat = null;
let pret = false;

function elem(tag, classe, texte) {
  const d = document.createElement(tag);
  if (classe) d.className = classe;
  if (texte !== undefined && texte !== null) d.textContent = String(texte);
  return d;
}

function initiale(texte) {
  const t = (texte || "?").trim();
  return t ? t[0].toUpperCase() : "?";
}

/** Construit une icone du jeu de symboles de chrome.html. */
const NS_SVG = "http://www.w3.org/2000/svg";
function icone(nom, taille) {
  const svg = document.createElementNS(NS_SVG, "svg");
  svg.setAttribute("class", taille === "petit" ? "ic petit" : "ic");
  const use = document.createElementNS(NS_SVG, "use");
  use.setAttribute("href", "#i-" + nom);
  svg.appendChild(use);
  return svg;
}

function arrondi(v) {
  return Math.round(v * 100) / 100;
}

/* ------------------------------------------------------------------ toast */

let minuterieToast = null;
/**
 * `action` (facultatif) : `{ libelle, m }` — un bouton dans le toast, qui envoie `{ m }` à l'hôte
 * (« Ouvrir à côté » d'une fenêtre surgissante bloquée). Ou `{ actions: [{ libelle, m }, …] }`
 * pour plusieurs boutons (« Ouvrir à côté » ET « Toujours autoriser ce site », 2026-12-13).
 * Le toast reste alors plus longtemps.
 */
function toast(message, action) {
  const t = document.getElementById("toast");
  if (!t) return;
  t.textContent = message;
  const actions = action ? (Array.isArray(action.actions) ? action.actions : [action]) : [];
  t.classList.toggle("avec-action", actions.length > 0);
  for (const a of actions) {
    if (!a || !a.libelle || !a.m) continue;
    const b = document.createElement("button");
    b.className = "toast-action";
    b.textContent = a.libelle;
    b.addEventListener("click", () => {
      versHote({ m: a.m });
      t.classList.remove("visible");
    });
    t.appendChild(b);
  }
  t.classList.add("visible");
  clearTimeout(minuterieToast);
  minuterieToast = setTimeout(() => t.classList.remove("visible"), actions.length ? 9000 : 5200);
}

/* --------------------------------------------------------------- API hote */

window.trame = {
  etat(nouvelEtat) {
    pret = true;
    const ancienne = etat && etat.hauteurFenetre ? `${etat.largeurFenetre}x${etat.hauteurFenetre}` : "";
    etat = nouvelEtat;
    // La fenetre a change de taille : les menus ouverts se referment (voir `tailleFenetreChangee`).
    if (ancienne && etat.hauteurFenetre && ancienne !== `${etat.largeurFenetre}x${etat.hauteurFenetre}`) tailleFenetreChangee();
    rendreFenetre(etat);
    if (surface === "rail") rendreRail(etat);
    else rendreBarre(etat);
  },
  budget(b) {
    if (!etat) return;
    etat.budget = b;
    rendreBudget();
  },
  resultats(r) {
    if (surface !== "barre") return;
    recevoirResultats(r);
  },
  /** Resultats venus plus tard (memoire de lecture, cherchee par un fil a part). */
  resultatsPlus(r) {
    if (surface !== "barre" || r.rid !== rid || !panneauOuvert) return;
    const deja = new Set(items.map((i) => i.id));
    const nouveaux = (r.items || []).filter((i) => !deja.has(i.id));
    lecturesAttendues = false;
    if (!nouveaux.length && items.length) return;
    items = items.concat(nouveaux);
    if (selection < 0 && items.length) selection = 0;
    rendreResultats();
  },
  /** Ctrl+/ : tous les raccourcis, tires de `notice.js` (la meme liste que la Notice). */
  calqueRaccourcis() {
    if (surface !== "barre") return;
    ouvrirCalqueRaccourcis();
  },
  menuPage(ancre) {
    if (surface !== "barre") return;
    ouvrirMenuPage(ancre);
  },
  /** Bulle du rail replie, relayee par l'hote (message `bulle`) : `texte` vide = la cacher. */
  bulle(b) {
    if (surface !== "barre" || !window.__trameBulles) return;
    if (b && b.texte) window.__trameBulles.carte(b.texte, b.y || 0, b.h || 0);
    else window.__trameBulles.cacher();
  },
  menuCommandes(liste) {
    if (surface === "rail") ouvrirCommandesRail(liste || []);
    else ouvrirMenuCommandes(liste || []);
  },
  /** Clic droit sur un acces du rail replie, relaye par l'hote : `{ acces, y, h }`. */
  menuAcces(x) {
    if (surface !== "barre" || !x || !x.acces) return;
    ouvrirMenuAccesBarre(x);
  },
  /** Ctrl+D ou l'etoile : la fenetre du favori de la page, sous l'etoile. */
  carteFavori(x) {
    if (surface !== "barre" || !x || !x.url) return;
    ouvrirCarteFavori(x);
  },
  toast,
  focusCouture(texte) {
    if (surface !== "barre") return;
    const champ = document.getElementById("couture");
    champ.focus();
    if (typeof texte === "string") {
      champ.value = texte;
      demander();
    } else champ.select();
    ouvrirPanneau();
  },
  /** Ctrl+Maj+F : le curseur dans le filtre du rail. Le rail vient peut-être de se déplier :
   *  tant qu'il est étroit, le champ est caché et ne peut pas prendre le focus. */
  focusFiltre(essai = 0) {
    if (surface !== "rail") return;
    const champ = document.getElementById("filtre-rail-champ");
    if (!champ) return;
    if (window.innerWidth < 130 && essai < 15) {
      setTimeout(() => window.trame.focusFiltre(essai + 1), 80);
      return;
    }
    champ.focus();
    champ.select();
  },
};

/* ===================================================== BARRE DE LA FENETRE */
/* Reglage « Barre de la fenetre » : hors du style « windows », la fenetre n'a pas de barre de
   titre. Les boutons (reduire, agrandir, fermer) sont dessines ici ; les zones vides du haut
   deplacent la fenetre, un double-clic l'agrandit, et la bande de 4 px tout en haut la
   redimensionne par le bord du haut. Le reste (bords gauche, droit et bas) est celui de Windows. */

const BOUTONS_FENETRE = [
  ["reduire", "f-reduire", "Réduire"],
  ["agrandir", "f-agrandir", "Agrandir"],
  ["fermer", "f-fermer", "Fermer"],
];

/** Zones qui deplacent la fenetre quand on les attrape dans le vide. */
const ZONES_GLISSER = ".titre-fenetre, .barre-ligne, .rail-tete";
/** Ce qui, dans ces zones, garde son propre clic. */
const PAS_GLISSER = "button, input, select, a, .couture, .pin-chips, .pastilles, .badge";

let styleFenetre = "";
let teintePosee = "";
let fenetreAgrandie = null;
let minuterieDispositions = 0;

function rendreFenetre(s) {
  const f = s.fenetre || {};
  const style = f.style || "windows";
  const agrandie = !!f.agrandie;
  if (style !== styleFenetre) {
    styleFenetre = style;
    document.body.dataset.fenetre = style;
  }
  // Teinte de la coquille (reglages > Apparence) : fonds, surfaces et accents, depuis la table
  // commune `ui/teintes.js` (la meme que les pastilles des reglages). Reposee seulement quand
  // elle change : l'etat arrive plusieurs fois par seconde.
  const teinte = (s && s.theme) || "defaut";
  const site = teinte === "dynamique" ? (s && s.teinteSite) || "" : "";
  if (window.TrameTeintes && teinte + "|" + site !== teintePosee) {
    teintePosee = teinte + "|" + site;
    window.TrameTeintes.appliquer(teinte, site);
  }
  // Style du rail replie (reglages > Apparence) : acces rapides et groupes, choisis separement.
  // Tout est en CSS (chrome.css, « styles du rail replie »), cle sur ces deux attributs.
  const rs = (s && s.railStyle) || {};
  const railAcces = rs.acces || "cases";
  const railOnglets = rs.onglets || "etiquettes";
  if (document.body.dataset.railAcces !== railAcces) document.body.dataset.railAcces = railAcces;
  if (document.body.dataset.railOnglets !== railOnglets) document.body.dataset.railOnglets = railOnglets;
  if (agrandie !== fenetreAgrandie) {
    fenetreAgrandie = agrandie;
    if (agrandie) document.body.dataset.agrandie = "1";
    else delete document.body.dataset.agrandie;
    for (const b of document.querySelectorAll('button[data-fenetre="agrandir"]')) {
      b.title = agrandie ? "Restaurer" : "Agrandir";
      const use = b.querySelector("use");
      if (use) use.setAttribute("href", agrandie ? "#i-f-restaurer" : "#i-f-agrandir");
    }
  }
  const titre = document.getElementById("titre-texte");
  if (titre && style === "bandeau") {
    const t = s.interne ? "Trame" : (s.titre || "Trame");
    if (titre.textContent !== t) titre.textContent = t;
  }
}

function initFenetre() {
  for (const zone of document.querySelectorAll(".boutons-fenetre")) {
    for (const [action, ic, titre] of BOUTONS_FENETRE) {
      const b = elem("button", action);
      b.dataset.fenetre = action;
      b.title = titre;
      b.appendChild(icone(ic));
      zone.appendChild(b);
    }
  }
  document.addEventListener("click", (e) => {
    const b = e.target.closest("button[data-fenetre]");
    if (!b) return;
    clearTimeout(minuterieDispositions);
    versHote({ m: "fenetre", action: b.dataset.fenetre });
  });
  // Survol du bouton agrandir : les dispositions d'ancrage de Windows 11, comme sur une vraie
  // barre de titre (ouvertes par Win+Z, voir app/fenetre.rs).
  document.addEventListener("mouseover", (e) => {
    const b = e.target.closest('.boutons-fenetre [data-fenetre="agrandir"]');
    if (!b) return;
    clearTimeout(minuterieDispositions);
    minuterieDispositions = setTimeout(() => {
      if (b.matches(":hover")) versHote({ m: "fenetre", action: "dispositions" });
    }, 700);
  });
  document.addEventListener("mouseout", (e) => {
    if (e.target.closest('.boutons-fenetre [data-fenetre="agrandir"]')) clearTimeout(minuterieDispositions);
  });
  document.addEventListener("mousedown", (e) => {
    if (e.button !== 0 || styleFenetre === "windows" || !styleFenetre) return;
    const bord = e.target.closest(".bord-haut");
    if (bord) {
      e.preventDefault();
      // Les coins du haut : le rail tient le coin gauche, la barre le coin droit.
      const coin = 10;
      let direction = "haut";
      if (surface === "rail" && e.clientX < coin) direction = "haut-gauche";
      if (surface === "barre" && e.clientX > window.innerWidth - coin) direction = "haut-droite";
      versHote({ m: "fenetre", action: "bord", bord: direction });
      return;
    }
    if (!e.target.closest(ZONES_GLISSER) || e.target.closest(PAS_GLISSER)) return;
    e.preventDefault();
    versHote({ m: "fenetre", action: e.detail === 2 ? "agrandir" : "deplacer" });
  });
}

