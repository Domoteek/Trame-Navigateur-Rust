/* Trame — logique des surfaces d'interface (rail + barre).
   Regle de securite : aucun titre d'onglet ni URL n'est insere via innerHTML.
   Un titre de page est une chaine hostile : `<img onerror=...>` s'executerait dans
   l'origine de l'interface, qui a le droit de commander le navigateur. Tout passe par
   textContent.

   POURQUOI TOUT EST DANS UNE FONCTION : wry definit `window.ipc` en propriete NON
   configurable. Un `const ipc` de premier niveau jette alors
   « Uncaught SyntaxError: Identifier 'ipc' has already been declared » et TOUT le
   script ne s'execute pas — ecran noir, sans erreur visible. Mesure du 2026-11-20. */

(function () {
  const params = new URLSearchParams(location.search);
const surface = params.get("surface") === "barre" ? "barre" : "rail";
const ipc = (o) => {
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
 * (« Ouvrir à côté » d'une fenêtre surgissante bloquée). Le toast reste alors plus longtemps.
 */
function toast(message, action) {
  const t = document.getElementById("toast");
  if (!t) return;
  t.textContent = message;
  t.classList.toggle("avec-action", !!action);
  if (action && action.libelle && action.m) {
    const b = document.createElement("button");
    b.className = "toast-action";
    b.textContent = action.libelle;
    b.addEventListener("click", () => {
      ipc({ m: action.m });
      t.classList.remove("visible");
    });
    t.appendChild(b);
  }
  t.classList.add("visible");
  clearTimeout(minuterieToast);
  minuterieToast = setTimeout(() => t.classList.remove("visible"), action ? 9000 : 5200);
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
    ipc({ m: "fenetre", action: b.dataset.fenetre });
  });
  // Survol du bouton agrandir : les dispositions d'ancrage de Windows 11, comme sur une vraie
  // barre de titre (ouvertes par Win+Z, voir app/fenetre.rs).
  document.addEventListener("mouseover", (e) => {
    const b = e.target.closest('.boutons-fenetre [data-fenetre="agrandir"]');
    if (!b) return;
    clearTimeout(minuterieDispositions);
    minuterieDispositions = setTimeout(() => {
      if (b.matches(":hover")) ipc({ m: "fenetre", action: "dispositions" });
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
      ipc({ m: "fenetre", action: "bord", bord: direction });
      return;
    }
    if (!e.target.closest(ZONES_GLISSER) || e.target.closest(PAS_GLISSER)) return;
    e.preventDefault();
    ipc({ m: "fenetre", action: e.detail === 2 ? "agrandir" : "deplacer" });
  });
}

/* ==================================================================== RAIL */

function rendreBudget() {
  if (!etat || !etat.budget) return;
  const b = etat.budget;
  const txt = document.getElementById("budget-txt");
  const jauge = document.getElementById("budget-jauge");
  // Le plafond baisse quand la memoire libre du PC manque : on le dit, sinon des onglets
  // s'endormiraient sans raison visible.
  const limite = b.auto && b.plafondChoisi && b.plafond < b.plafondChoisi;
  if (txt) {
    txt.textContent =
      `${b.reveilles} éveillé(s) · ${b.endormis} en veille · ${Math.round(b.mo)} Mo` +
      (limite ? " · mémoire juste" : "");
    txt.classList.toggle("limite", !!limite);
    const lignes = [
      `Mémoire réelle de l'application : ${b.mo} Mo sur ${b.processus} processus`,
      b.extensionsProcessus
        ? `dont extensions Chrome : ${Math.round(b.extensionsMo)} Mo (${b.extensionsProcessus} processus)`
        : "aucune extension Chrome en cours d'exécution",
      b.dispoMo ? `Mémoire libre du PC : ${Math.round(b.dispoMo)} Mo` : "",
      limite
        ? `Mémoire libre faible : ${b.plafond} onglet(s) ouvert(s) au plus au lieu de ${b.plafondChoisi}. Les plus froids s'endorment ; rien n'est fermé.`
        : `Jusqu'à ${b.plafond} onglet(s) ouvert(s) ; une mise en veille détruit la webview, rien n'est fermé.`,
    ];
    txt.title = lignes.filter(Boolean).join("\n");
    // Rail replie : le texte est cache, la jauge porte le detail.
    document.getElementById("budget").title = txt.textContent + "\n" + txt.title;
  }
  const ratio = b.plafond > 0 ? Math.min(1, b.reveilles / b.plafond) : 0;
  if (jauge) jauge.style.width = `${Math.round(ratio * 100)}%`;
  // Rail replie : la jauge devient l'anneau autour du bouton Veille, qui porte aussi son detail.
  const veille = document.getElementById("btn-veille");
  if (veille) {
    veille.style.setProperty("--jauge", `${Math.round(ratio * 100)}%`);
    const base = "Endormir maintenant les onglets froids (leur page se ferme, l'onglet reste)";
    veille.title = txt ? `${base}\n\n${txt.textContent}\n${txt.title}` : base;
  }
}

/* Couleur d'un fil dans le rail replie : tiree de son identifiant, donc stable d'une session a
   l'autre. Un fil cloisonne garde l'ambre, sa marque partout ailleurs. */
const COULEURS_FIL = ["#5eead4", "#f0a35e", "#60a5fa", "#a78bfa", "#f472b6", "#facc15", "#34d399", "#fb7185"];
function couleurFil(f) {
  if (f.cloison) return "#fbbf24";
  let h = 0;
  for (const c of String(f.id)) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return COULEURS_FIL[h % COULEURS_FIL.length];
}

/* Couleur d'un site : stable, tiree du domaine. Elle ne sert qu'**a defaut de favicon** — une
   vraie icone dit toujours mieux qu'une teinte, mais deux onglets sans favicon se ressemblaient
   exactement (« Login » de Nginx et « Login » de Vaultwarden donnaient le meme L gris, releve du
   2026-12-04). La tuile garde donc la couleur de son site d'une session a l'autre. */
const COULEURS_SITE = [
  "#60a5fa", "#f472b6", "#34d399", "#fbbf24", "#a78bfa", "#22d3ee",
  "#fb923c", "#e879f9", "#4ade80", "#f87171", "#38bdf8", "#c084fc",
];
function teinteSite(cle) {
  let h = 0;
  for (const c of String(cle || "?")) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return COULEURS_SITE[h % COULEURS_SITE.length];
}

/* Deux lettres du site : « ovhcloud.com » donne OV, « github.com » GI. Une adresse IP n'a pas de
   lettres utiles (« 192.168.1.5 » ne dirait rien) : on retombe alors sur le titre. */
function lettresSite(o) {
  const bouts = String(o.domaine || "").replace(/^www\./, "").split(".");
  let base = bouts.length > 1 ? bouts[bouts.length - 2] : bouts[0] || "";
  if (!/[a-z\u00c0-\u00ff]/i.test(base)) base = String(o.titre || "?").replace(/[^A-Za-z\u00c0-\u00ff]/g, "");
  return (base.slice(0, 2) || "?").toUpperCase();
}

/* La tuile d'un onglet : le favicon du site, ou deux lettres de son domaine sur sa teinte. */
function pastilleOnglet(o) {
  const p = elem("span", "pastille");
  const lettre = () => {
    p.classList.add("lettre", "teinte");
    p.style.background = teinteSite(o.domaine || o.titre);
    p.textContent = lettresSite(o);
  };
  if (o.favicon && /^https?:|^data:/.test(o.favicon)) {
    const img = document.createElement("img");
    img.src = o.favicon;
    img.alt = "";
    img.onerror = () => {
      img.remove();
      lettre();
    };
    p.appendChild(img);
  } else {
    lettre();
  }
  return p;
}

/* Le domaine redit-il deja le nom du fil ? Sous « aliexpress.com », la ligne « aliexpress.com »
   n'apprend rien : elle est retiree, et le titre gagne la hauteur qu'elle prenait. */
function reditNom(nom, domaine) {
  if (!nom || !domaine) return false;
  const bouts = domaine.replace(/^www\./, "").toLowerCase().split(".");
  const base = (bouts.length > 1 ? bouts[bouts.length - 2] : bouts[0] || "").toLowerCase();
  const n = nom.toLowerCase().replace(/[^a-z0-9]/g, "");
  return base.length >= 3 && n.includes(base.slice(0, Math.min(base.length, 6)));
}

/* Combien de fois chaque adresse est ouverte : 7 adresses en double chez Clement le 2026-12-04,
   17 onglets sur 76. Rempli par `rendreRail`, lu par `ligneOnglet`. */
let occurrences = new Map();
/* Onglet que le rail doit amener à l'écran et faire briller au prochain dessin (après un dépôt
   sur « Déposer ici pour ouvrir un nouveau fil »). */
let ongletAMontrer = null;

/* Fil ferme, rail replie : ses icones empilees sur une ligne (3 au plus, la 3e devient « +N »). */
function pileFil(f, onglets) {
  const pile = elem("button", "fil-pile");
  pile.title = `${f.nom} : ${onglets.length} onglet(s) — cliquer pour déplier`;
  const montres = onglets.length > 3 ? onglets.slice(0, 2) : onglets;
  for (const o of montres) pile.appendChild(pastilleOnglet(o));
  if (onglets.length > 3) pile.appendChild(elem("span", "pastille lettre plus", `+${onglets.length - 2}`));
  pile.onclick = (e) => {
    e.stopPropagation();
    ipc({ m: "filReplier", id: f.id, replie: false });
  };
  return pile;
}

/* Replier ou deplier un fil. Un fil replie *d'office* (tous ses onglets froids) se deplie pour la
   session, sans toucher a la session enregistree : le pli automatique se referme au redemarrage,
   il ne devient pas un reglage. Les autres fils gardent le reglage d'avant. */
function basculerFil(f, autoReplie) {
  if (autoReplie || ouvertsDeForce.has(f.id)) {
    if (ouvertsDeForce.has(f.id)) ouvertsDeForce.delete(f.id);
    else ouvertsDeForce.add(f.id);
    signatureRail = null; // force le redessin, la signature ne connait pas ce pli
    rendreRail(etat);
    return;
  }
  ipc({ m: "filReplier", id: f.id, replie: !f.replie });
}

function rendreSuggestion(s) {
  const zone = document.getElementById("suggestion");
  if (!zone) return;
  if (!s.suggestion) {
    zone.hidden = true;
    return;
  }
  const sug = s.suggestion;
  zone.hidden = false;
  const txt = document.getElementById("suggestion-txt");
  txt.textContent = "";
  txt.appendChild(document.createTextNode("« "));
  txt.appendChild(elem("b", null, sug.nomA));
  txt.appendChild(document.createTextNode(" » et « "));
  txt.appendChild(elem("b", null, sug.nomB));
  txt.appendChild(document.createTextNode(" » se ressemblent."));
  const oui = document.getElementById("suggestion-oui");
  oui.onclick = () => {
    ipc({ m: "fusionner", a: sug.a, b: sug.b });
    zone.hidden = true;
  };
  document.getElementById("suggestion-non").onclick = () => {
    zone.hidden = true;
  };
}

/* =================================================================== FILTRE DU RAIL
   Demande du 2026-12-11 : « j'ai du mal à retrouver ce que je cherche » dans 61 onglets.
   Variante 1A de docs/maquettes/rail-filtre.html : le rail ne garde QUE les onglets trouvés,
   surlignés, dans leurs groupes dépliés (« 2 / 11 »). La 1C (les autres estompés, rien ne
   disparaît) a été livrée d'abord en 0.4.129 : il fallait encore défiler loin (Clément,
   même jour). ↑ ↓ choisissent, Entrée
   ouvre, Échap vide et rend la main à la page. Le texte vit ici seulement (pas de session). */
let filtreRail = "";
let filtreChoix = 0;

const sansAccents = (t) => (t || "").normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
function motsDuFiltre() {
  return sansAccents(filtreRail).split(/\s+/).filter(Boolean);
}
/** Tous les mots dans le titre, l'adresse, le site ou le nom du groupe. */
function ongletCorrespond(o, nomFil, mots) {
  const foin = sansAccents([o.titre, o.urlCourte, o.domaine, nomFil].join(" "));
  return mots.every((m) => foin.includes(m));
}
/** Remplace le texte d'un span par le même texte, mots trouvés dans des <mark>. */
function surlignerTexte(span, mots) {
  if (!span || !mots.length) return;
  const texte = span.textContent;
  const n = sansAccents(texte);
  // La forme sans accents a la même longueur que le texte (lettres latines) : sinon, on laisse.
  if (n.length !== texte.length) return;
  const marque = new Array(texte.length).fill(false);
  for (const m of mots) {
    for (let i = n.indexOf(m); i >= 0; i = n.indexOf(m, i + 1)) {
      for (let k = i; k < i + m.length; k++) marque[k] = true;
    }
  }
  if (!marque.includes(true)) return;
  span.textContent = "";
  for (let i = 0; i < texte.length; ) {
    let j = i;
    while (j < texte.length && marque[j] === marque[i]) j++;
    if (marque[i]) span.appendChild(elem("mark", "trouve", texte.slice(i, j)));
    else span.appendChild(document.createTextNode(texte.slice(i, j)));
    i = j;
  }
}
function lignesTrouvees() {
  return Array.from(document.querySelectorAll("#fils .onglet.trouve"));
}
/** Marque la ligne choisie (↑ ↓) et l'amène à l'écran, sans reconstruire le rail. */
function marquerChoix(defiler) {
  const lignes = lignesTrouvees();
  if (!lignes.length) return;
  filtreChoix = Math.max(0, Math.min(filtreChoix, lignes.length - 1));
  lignes.forEach((l, i) => l.classList.toggle("choisi", i === filtreChoix));
  if (defiler) lignes[filtreChoix].scrollIntoView({ block: "nearest" });
}
function majCompteFiltre(n) {
  const compte = document.getElementById("filtre-rail-compte");
  const touche = document.getElementById("filtre-rail-touche");
  const zone = document.getElementById("filtre-rail");
  if (!compte) return;
  const actif = !!motsDuFiltre().length;
  compte.textContent = actif ? (n === 1 ? "1 onglet" : `${n} onglets`) : "";
  if (touche) touche.hidden = actif || document.activeElement === document.getElementById("filtre-rail-champ");
  const effacer = document.getElementById("filtre-rail-effacer");
  if (effacer) effacer.hidden = !filtreRail;
  if (zone) zone.classList.toggle("actif", actif);
}
function viderFiltre(rendreLaMain) {
  const champ = document.getElementById("filtre-rail-champ");
  filtreRail = "";
  filtreChoix = 0;
  if (champ) {
    champ.value = "";
    if (rendreLaMain) champ.blur();
  }
  if (etat) rendreRail(etat);
  // Rendre le clavier à la page affichée : le rail est une webview à part.
  if (rendreLaMain && etat && etat.actif) ipc({ m: "activer", id: etat.actif });
}
function brancherFiltre() {
  const champ = document.getElementById("filtre-rail-champ");
  if (!champ) return;
  champ.addEventListener("input", () => {
    filtreRail = champ.value;
    filtreChoix = 0;
    if (etat) rendreRail(etat);
    marquerChoix(true);
  });
  // La croix vide le champ et y laisse le curseur, prêt pour une autre recherche.
  const effacer = document.getElementById("filtre-rail-effacer");
  if (effacer) {
    effacer.addEventListener("pointerdown", (e) => e.preventDefault()); // garder le focus dans le champ
    effacer.addEventListener("click", (e) => {
      e.preventDefault();
      viderFiltre(false);
      champ.focus();
    });
  }
  champ.addEventListener("focus", () => majCompteFiltre(lignesTrouvees().length));
  champ.addEventListener("blur", () => majCompteFiltre(lignesTrouvees().length));
  champ.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      filtreChoix += e.key === "ArrowDown" ? 1 : -1;
      marquerChoix(true);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const ligne = lignesTrouvees()[filtreChoix];
      if (ligne) {
        const id = Number(ligne.dataset.onglet);
        filtreRail = "";
        champ.value = "";
        champ.blur();
        if (etat) rendreRail(etat);
        ipc({ m: "activer", id });
      } else if (champ.value.trim()) {
        ipc({ m: "coutureAvec", q: champ.value.trim() });
      }
    }
    // Échap : voir `window.__trame_echap` (raccourcis.js la prend avant le champ).
  });
}
/** Ligne au bas du rail filtré : la même recherche, dans la Couture (historique, favoris, lu). */
function ligneAilleurs(q) {
  const b = elem("button", "filtre-ailleurs");
  b.appendChild(icone("search", "petit"));
  const t = elem("span");
  t.appendChild(document.createTextNode("Chercher « "));
  t.appendChild(elem("b", null, q));
  t.appendChild(document.createTextNode(" » aussi dans l'historique, les favoris et les pages lues"));
  b.appendChild(t);
  b.title = "Ouvrir la Couture avec cette recherche (Ctrl+K)";
  b.onclick = () => ipc({ m: "coutureAvec", q });
  return b;
}

/* =================================================================== ÉPINGLÉS
   Variante 1A de docs/maquettes/epingles-favoris.html (2026-12-12) : les onglets épinglés
   (Gmail, une messagerie, Home Assistant) sont des tuiles sous les accès rapides, hors des fils.
   Un accès rapide OUVRE un site ; une tuile EST un onglet ouvert. Le titre se lit au survol ;
   un compte entre parenthèses dans le titre (« Boîte de réception (3) ») devient une pastille.
   Clic : l'afficher ; clic droit : son menu (Désépingler). */
let signatureOngletsEpingles = null;
/** « (3) » ou « (12+) » au début ou dans le titre : les messages non lus que le site annonce. */
function nonLus(titre) {
  const m = /\((\d{1,4})\+?\)/.exec(titre || "");
  return m && Number(m[1]) > 0 ? m[1] : "";
}
function rendreOngletsEpingles(s) {
  const zone = document.getElementById("epingles");
  if (!zone) return;
  const liste = (s.onglets || []).filter((o) => o.epingle);
  const signature = JSON.stringify(liste.map((o) => [o.id, o.titre, o.favicon, o.actif, o.eveille, o.domaine]));
  if (signature === signatureOngletsEpingles) return;
  signatureOngletsEpingles = signature;
  zone.textContent = "";
  zone.hidden = !liste.length;
  for (const o of liste) {
    const b = elem("button", "tuile-epingle" + (o.actif ? " actif" : "") + (o.eveille ? "" : " endormi"));
    b.dataset.onglet = o.id;
    b.title = `${o.titre || o.urlCourte}\n${o.domaine || "page interne"}\nÉpinglé — clic droit : Désépingler`;
    b.setAttribute("aria-label", `${o.titre || o.urlCourte} (épinglé)`);
    b.appendChild(pastilleOnglet(o));
    const n = nonLus(o.titre);
    if (n) b.appendChild(elem("span", "non-lus", n));
    b.onclick = () => ipc({ m: "activer", id: o.id });
    b.oncontextmenu = (e) => {
      e.preventDefault();
      ipc({ m: "menuPage", id: o.id, y: Math.round(e.clientY) });
    };
    zone.appendChild(b);
  }
}

/* =================================================================== RÉCENTS
   Point 3 du plan du 2026-12-12 : un bouton de la tête du rail montre TOUS les onglets à plat,
   du plus récemment vu au plus ancien, le nom du fil en petit — pour « ce que je regardais il y
   a cinq minutes ». Un second clic rend le rail habituel. Le filtre s'y applique aussi. Ce n'est
   qu'une vue : rien n'est déplacé, et elle ne survit pas au redémarrage. */
let vueRecents = false;
const vuIlYA = (o) => (o.derniereVisite == null ? Infinity : o.derniereVisite);
function ongletsRecents(s) {
  return s.onglets.filter((o) => !o.rdv).sort((a, b) => vuIlYA(a) - vuIlYA(b) || b.id - a.id);
}
function basculerRecents() {
  vueRecents = !vueRecents;
  const b = document.getElementById("btn-recents");
  if (b) b.classList.toggle("ouvert", vueRecents);
  const fils = document.getElementById("fils");
  if (fils) fils.scrollTop = 0;
  if (etat) rendreRail(etat);
}
/** La vue Récents : une liste plate, rend le nombre de lignes trouvées par le filtre. */
function rendreRecents(conteneur, s, mots) {
  const liste = elem("div", "recents");
  let trouves = 0;
  for (const o of ongletsRecents(s)) {
    const f = (s.fils || []).find((x) => x.id === o.fil) || {};
    if (mots.length && !ongletCorrespond(o, f.nom, mots)) continue;
    const ligne = ligneOnglet(o);
    ligne.draggable = false; // ranger se fait dans le rail habituel, pas dans une vue triée
    const dom = ligne.querySelector(".domaine") || ligne.querySelector(".texte").appendChild(elem("span", "domaine", ""));
    const quand = o.actif ? "affiché" : ageCourt(vuIlYA(o));
    dom.textContent = [quand, o.domaine || (o.interne ? "page interne" : ""), f.nom].filter(Boolean).join(" · ");
    if (mots.length) {
      trouves++;
      ligne.classList.add("trouve");
      surlignerTexte(ligne.querySelector(".titre"), mots);
      surlignerTexte(dom, mots);
    }
    liste.appendChild(ligne);
  }
  conteneur.appendChild(liste);
  return trouves;
}
/** « 3 min », « 2 h », « 4 j » : depuis le dernier affichage. */
function ageCourt(secondes) {
  if (!isFinite(secondes) || secondes >= REVUE_INFINI) return "jamais vu";
  if (secondes < 60) return "à l'instant";
  if (secondes < 3600) return `${Math.floor(secondes / 60)} min`;
  if (secondes < 86400) return `${Math.floor(secondes / 3600)} h`;
  return `${Math.floor(secondes / 86400)} j`;
}

/* =================================================================== RANGER PAR SITE
   Variante 2B de docs/maquettes/rail-filtre.html : un bouton dans la tête du rail, un aperçu à
   cocher, « Ranger », puis « Défaire » pendant 30 s. Seuls les groupes d'un seul site sont
   proposés (l'hôte les calcule : `rangementSite`) ; un groupe renommé à la main garde son nom. */
let minuterieDefaire = null;
function nomRangement(g, s) {
  const fils = (g.fils || []).map((id) => (s.fils || []).find((f) => f.id === id)).filter(Boolean);
  const humain = fils.find((f) => !f.auto);
  return humain ? humain.nom : g.site;
}
function majBoutonRanger(s) {
  const b = document.getElementById("btn-ranger-site");
  if (!b) return;
  const liste = s.rangementSite || [];
  b.hidden = !liste.length;
  const groupes = liste.reduce((n, g) => n + g.fils.length, 0);
  b.title = liste.length
    ? `Ranger par site : ${groupes} groupes ne contiennent qu'un même site (${liste.map((g) => g.site).join(", ")}) — les rassembler`
    : "Ranger par site";
  const apercu = document.getElementById("ranger-site");
  if (apercu && !apercu.hidden && !liste.length) fermerRangerSite();
}
function fermerRangerSite() {
  const apercu = document.getElementById("ranger-site");
  if (apercu) apercu.hidden = true;
  const fils = document.getElementById("fils");
  if (fils) fils.hidden = false;
  const b = document.getElementById("btn-ranger-site");
  if (b) b.classList.remove("ouvert");
}
function ouvrirRangerSite() {
  const apercu = document.getElementById("ranger-site");
  if (!apercu || !etat) return;
  if (!apercu.hidden) return fermerRangerSite();
  const liste = etat.rangementSite || [];
  if (!liste.length) return;
  apercu.textContent = "";
  apercu.appendChild(elem("div", "rs-titre", "Ranger par site"));
  apercu.appendChild(
    elem("div", "rs-aide", "Ces groupes ne contiennent chacun qu'un seul site. Décoche ceux que tu veux garder séparés ; un nom donné à la main est gardé.")
  );
  const cases = [];
  for (const g of liste) {
    const bloc = elem("label", "rs-groupe");
    const c = document.createElement("input");
    c.type = "checkbox";
    c.checked = true;
    cases.push([c, g]);
    bloc.appendChild(c);
    const txt = elem("span", "rs-txt");
    txt.appendChild(elem("span", "rs-vers", `${nomRangement(g, etat)} · ${g.onglets} onglets`));
    const noms = g.fils.map((id) => ((etat.fils || []).find((f) => f.id === id) || {}).nom).filter(Boolean);
    txt.appendChild(elem("span", "rs-de", "réunit " + noms.map((n) => `« ${n} »`).join(", ")));
    bloc.appendChild(txt);
    apercu.appendChild(bloc);
  }
  const pied = elem("div", "rs-pied");
  const ok = elem("button", "rs-ok", "Ranger");
  ok.onclick = () => {
    const groupes = cases.filter(([c]) => c.checked).map(([, g]) => g.fils);
    fermerRangerSite();
    if (!groupes.length) return;
    ipc({ m: "rangerParSite", groupes });
    montrerDefaire(groupes.length === 1 ? "1 site rassemblé." : `${groupes.length} sites rassemblés.`);
  };
  const non = elem("button", "rs-non", "Annuler");
  non.onclick = fermerRangerSite;
  pied.appendChild(ok);
  pied.appendChild(non);
  apercu.appendChild(pied);
  document.getElementById("fils").hidden = true;
  apercu.hidden = false;
  document.getElementById("btn-ranger-site").classList.add("ouvert");
}
function montrerDefaire(texte) {
  const zone = document.getElementById("ranger-defaire");
  if (!zone) return;
  document.getElementById("ranger-defaire-txt").textContent = texte;
  document.getElementById("ranger-defaire-btn").hidden = false;
  document.getElementById("ranger-defaire-btn").textContent = "Défaire";
  clearTimeout(minuterieToastRail);
  zone.hidden = false;
  clearTimeout(minuterieDefaire);
  minuterieDefaire = setTimeout(() => (zone.hidden = true), 30000);
  document.getElementById("ranger-defaire-btn").onclick = () => {
    clearTimeout(minuterieDefaire);
    zone.hidden = true;
    ipc({ m: "rangerParSiteDefaire" });
  };
}

/** Ferme les autres onglets ouverts sur exactement la même adresse que `o`, qui reste. */
function fermerCopies(o) {
  if (!etat) return;
  const autres = etat.onglets.filter((x) => x.url === o.url && x.id !== o.id);
  for (const x of autres) ipc({ m: "fermer", id: x.id });
  if (autres.length) toastRail(autres.length === 1 ? "1 copie fermée — Ctrl+Maj+T la rouvre." : `${autres.length} copies fermées — Ctrl+Maj+T rouvre la dernière.`);
}
/** Petit message en bas du rail (le toast de Trame vit dans la barre, pas ici). */
let minuterieToastRail = null;
function toastRail(texte) {
  const zone = document.getElementById("ranger-defaire");
  if (!zone) return;
  document.getElementById("ranger-defaire-txt").textContent = texte;
  const btn = document.getElementById("ranger-defaire-btn");
  btn.hidden = true;
  zone.hidden = false;
  clearTimeout(minuterieToastRail);
  minuterieToastRail = setTimeout(() => {
    zone.hidden = true;
    btn.hidden = false;
  }, 5000);
}

function ligneOnglet(o) {
  const d = elem("div", "onglet" + (o.actif ? " actif" : "") + (o.eveille ? "" : " endormi"));
  d.dataset.palier = o.palier;
  d.dataset.onglet = o.id;
  d.draggable = true;
  d.title = `${o.titre || o.urlCourte}\n${o.domaine || "page interne"}\n${o.eveille ? "éveillé" : "en veille — un clic le réveille"}\nvitalité ${arrondi(o.vitalite)} (${o.palier})`;

  d.appendChild(elem("span", "noeud"));
  d.appendChild(pastilleOnglet(o));

  const nomDuFil = (etat && (etat.fils || []).find((f) => f.id === o.fil)) || {};
  const texte = elem("span", "texte");
  texte.appendChild(elem("span", "titre", o.titre || o.urlCourte || "Nouvel onglet"));
  if (!reditNom(nomDuFil.nom, o.domaine)) {
    texte.appendChild(elem("span", "domaine", o.domaine || (o.interne ? "page interne" : "")));
  }
  d.appendChild(texte);

  const marques = elem("span", "marques");
  if (o.ancre) marques.appendChild(elem("span", "marque-mini ancre", "ancre"));
  if (o.alire) marques.appendChild(elem("span", "marque-mini alire", "à lire"));
  if (o.revenu) marques.appendChild(elem("span", "marque-mini revenu", "revenu"));
  if (o.fermeture) marques.appendChild(elem("span", "marque-mini fermeture", "ferme " + heure(o.fermeture)));
  // La meme adresse ouverte ailleurs : un compte, pas une alarme. Rien n'est ferme, rien n'est
  // propose — le principe du concept est de suggerer, jamais de reorganiser d'office.
  const copies = occurrences.get(o.url) || 1;
  if (copies > 1) {
    // Point 4 du plan du 2026-12-12 : le compte devient un bouton. Il garde CET onglet et ferme
    // les autres ouverts sur exactement la même adresse — jamais d'office, toujours d'un clic.
    const dbl = elem("button", "marque-mini double", `×${copies}`);
    dbl.title = `Fermer les copies : la même adresse est ouverte ${copies} fois — garder celle-ci et fermer les ${copies - 1} autre(s)`;
    dbl.onclick = (e) => {
      e.stopPropagation();
      fermerCopies(o);
    };
    marques.appendChild(dbl);
  }
  const cote = etat && etat.carnet && etat.carnet.cote;
  // Les marques ne disent que ce qui est A L'ECRAN : une paire en attente (l'onglet affiche
  // n'est plus l'un des deux) laissait deux etiquettes « gauche » / « droite » trompeuses.
  if (cote && cote.affiche && (cote.gauche === o.id || cote.droite === o.id)) {
    marques.appendChild(elem("span", "marque-mini cote", cote.gauche === o.id ? "gauche" : "droite"));
  }
  if (!o.eveille) marques.appendChild(elem("span", "marque-mini veille", "veille"));
  if (marques.childNodes.length) d.appendChild(marques);

  // Haut-parleur : l'onglet joue du son (clic = couper) ou son son est coupe (clic = rendre).
  if (o.son || o.muet) {
    const son = elem("button", "son" + (o.muet ? " coupe" : ""));
    son.title = o.muet ? "Son coupé — cliquer pour le rendre" : "Cet onglet joue du son — cliquer pour le couper";
    son.setAttribute("aria-label", son.title);
    son.appendChild(icone(o.muet ? "muet" : "son", "petit"));
    son.onclick = (e) => {
      e.stopPropagation();
      ipc({ m: "muet", id: o.id });
    };
    d.appendChild(son);
  }

  const fermer = elem("button", "fermer");
  fermer.title = "Fermer l'onglet";
  fermer.appendChild(icone("x", "petit"));
  fermer.onclick = (e) => {
    e.stopPropagation();
    ipc({ m: "fermer", id: o.id });
  };
  d.appendChild(fermer);

  // Maj+clic : a cote de la page affichee. Clic droit : le menu de cette page.
  d.onclick = (e) => ipc(e.shiftKey && !o.actif ? { m: "coteAvec", id: o.id } : { m: "activer", id: o.id });
  d.oncontextmenu = (e) => {
    e.preventDefault();
    // Hauteur du clic : le menu s'ouvre a cote de l'onglet, pas en haut a droite.
    ipc({ m: "menuPage", id: o.id, y: Math.round(e.clientY) });
  };
  d.title += "\nMaj+clic : à côté de la page affichée · clic droit : rendez-vous, guet…";
  d.addEventListener("dragstart", (e) => {
    e.dataTransfer.setData("text/plain", String(o.id));
    e.dataTransfer.effectAllowed = "move";
    const conteneur = document.getElementById("fils");
    if (conteneur) conteneur.classList.add("rangement");
  });
  d.addEventListener("dragend", () => {
    const conteneur = document.getElementById("fils");
    if (conteneur) conteneur.classList.remove("rangement");
    for (const n of document.querySelectorAll("#fils .onglet.avant, #fils .onglet.apres")) {
      n.classList.remove("avant", "apres");
    }
    for (const n of document.querySelectorAll("#fils .survol-tissage")) {
      n.classList.remove("survol-tissage");
    }
  });
  /* Glisser un onglet ENTRE deux onglets : c'est la POSITION qu'on demande, pas le fil.
     Sans cela, un onglet ne pouvait que changer de groupe (depot sur l'en-tete), jamais
     s'ordonner a l'interieur d'un groupe (demande de Clement, 2026-11-26). Moitie haute d'un
     onglet : devant lui. Moitie basse : devant le suivant (donc juste apres lui) ; apres le
     dernier, « a la fin » (`avant: 0`). Le fil de l'onglet vise est envoye aussi, pour que le
     depot sur un onglet d'un AUTRE groupe change de groupe ET de place, d'un seul geste. */
  d.addEventListener("dragover", (e) => {
    e.preventDefault();
    e.stopPropagation(); // le fil en dessous ne doit pas prendre ce depot
    const r = d.getBoundingClientRect();
    const dessus = e.clientY < r.top + r.height / 2;
    d.classList.toggle("avant", dessus);
    d.classList.toggle("apres", !dessus);
  });
  d.addEventListener("dragleave", () => d.classList.remove("avant", "apres"));
  d.addEventListener("drop", (e) => {
    e.preventDefault();
    e.stopPropagation();
    d.classList.remove("avant", "apres");
    const source = Number(e.dataTransfer.getData("text/plain"));
    if (!source || source === o.id) return;
    const r = d.getBoundingClientRect();
    const dessus = e.clientY < r.top + r.height / 2;
    const liste = d.parentElement ? Array.from(d.parentElement.querySelectorAll(".onglet")) : [];
    const suivant = liste[liste.indexOf(d) + 1];
    const avant = dessus ? o.id : suivant ? Number(suivant.dataset.onglet) : 0;
    ipc({ m: "ongletDeplacer", id: source, avant, fil: o.fil });
  });
  return d;
}

/// Signature de ce qui est dessine dans le rail. Les champs qui ne changent pas l'affichage
/// (positions de lecture, date de creation, vitalite exacte) n'y sont pas : ils declencheraient
/// des reconstructions inutiles.
function signatureDuRail(s) {
  const fils = (s.fils || []).map((f) => f.id + ":" + f.nom + ":" + (f.replie ? 1 : 0) + ":" + (f.cloison ? "C" : "")).join("|");
  const onglets = (s.onglets || [])
    .map(
      (o) =>
        o.id +
        ":" +
        o.fil +
        ":" +
        (o.titre || "") +
        ":" +
        (o.domaine || "") +
        (o.actif ? "A" : "") +
        (o.eveille ? "E" : "") +
        (o.ancre ? "N" : "") +
        (o.epingle ? "P" : "") +
        (o.alire ? "L" : "") +
        (o.rdv ? "R" : "") +
        (o.revenu ? "V" : "") +
        (o.fermeture ? "F" + o.fermeture : "") +
        (o.son ? "S" : "") +
        (o.muet ? "M" : "") +
        ":" +
        o.palier +
        (o.favicon ? o.favicon : "")
    )
    .join("|");
  const c = (s.carnet && s.carnet.cote) || null;
  return fils + "#" + onglets + "#" + (c ? c.gauche + ":" + c.droite + ":" + c.affiche : "");
}

/* Bande d'acces rapides du rail, sous le logo : 10 places (carnet.accesRailMax).
   Un clic ouvre le site dans un nouvel onglet, a chaque fois ; « + » ajoute le site
   de la page affichee ; glisser une icone sur une autre la range devant elle ; deposer un
   onglet sur la bande ajoute son site ; clic droit : ouvrir, renommer, changer l'adresse,
   retirer du rail, supprimer. Tous les acces rapides se gerent aussi sur le Nouvel onglet. */
let signatureBande = null;
let glisseRail = null; // url de l'icone deplacee dans la bande
function rendreBandeAcces(s) {
  const bande = document.getElementById("bande-acces");
  if (!bande) return;
  const tous = (s.carnet && s.carnet.acces) || [];
  const liste = tous.filter((a) => a.rail);
  const max = (s.carnet && s.carnet.accesRailMax) || 10;
  const pageWeb = !!(s.carnet && s.carnet.pageWeb);
  const signature = JSON.stringify([tous.map((a) => [a.url, a.titre, a.icone, a.ouvert, a.rail]), max, pageWeb]);
  if (signature === signatureBande || glisseRail) return;
  signatureBande = signature;
  bande.textContent = "";
  bande.hidden = false;
  for (const a of liste.slice(0, max)) bande.appendChild(iconeRail(a, tous));
  if (liste.length < max) {
    const plus = elem("button", "acces ajout");
    plus.appendChild(icone("plus", "petit"));
    plus.title = pageWeb
      ? "Ajouter le site de cette page au rail\n(ou déposer un onglet ici)"
      : "Ouvre une page web, puis « + » pour ajouter son site\n(ou déposer un onglet ici)";
    plus.onclick = () => ipc({ m: "accesDepuisOnglet", actif: true, rail: true });
    plus.oncontextmenu = (e) => {
      e.preventDefault();
      ipc({ m: "nouvelOnglet" });
    };
    bande.appendChild(plus);
    // Pas de places vides dessinees : la bande ne prend que ce qu'elle montre (retour de
    // Clement, 2026-11-22 : deux rangees de pointilles « faisaient vide »).
  }
}

function iconeRail(a, tous) {
  const b = elem("button", "acces");
  b.title = `${a.titre}\n${a.url}` + "\nClic : nouvel onglet · clic droit : modifier · glisser : ranger";
  const lettre = elem("span", "lettre", (a.titre || a.domaine || "?").trim().charAt(0).toUpperCase());
  lettre.style.background = teinteAcces(a.domaine || a.url);
  if (a.icone) {
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.referrerPolicy = "no-referrer";
    img.onerror = () => img.replaceWith(lettre);
    img.src = a.icone;
    b.appendChild(img);
  } else {
    b.appendChild(lettre);
  }
  if (a.ouvert) b.appendChild(elem("i", "ouvert"));
  b.onclick = () => ipc({ m: "accesOuvrir", url: a.url, nouveau: true });
  b.oncontextmenu = (e) => {
    e.preventDefault();
    if (window.innerWidth < 180) {
      // Rail replie : trop etroit pour le menu. La barre le dessine, colle au rail a la hauteur
      // de l'icone (l'hote relaie `menuAcces`). Avant, on ouvrait un Nouvel onglet a la place :
      // « le clic droit ne fonctionne pas » (Clement, 2026-11-23).
      ipc({
        m: "menuAcces",
        acces: { titre: a.titre || "", url: a.url, groupe: a.groupe || "" },
        y: Math.round(b.getBoundingClientRect().top),
      });
      return;
    }
    ouvrirMenuAccesRail(a, b);
  };
  b.draggable = true;
  b.addEventListener("dragstart", (e) => {
    glisseRail = a.url;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/x-trame-acces", a.url);
    setTimeout(() => b.classList.add("glisse"), 0);
  });
  b.addEventListener("dragend", () => {
    glisseRail = null;
    b.classList.remove("glisse");
    signatureBande = null;
    if (etat) rendreBandeAcces(etat);
  });
  b.addEventListener("dragover", (e) => {
    if (!glisseRail || glisseRail === a.url) return;
    e.preventDefault();
    e.stopPropagation();
    b.classList.add("cible");
  });
  b.addEventListener("dragleave", () => b.classList.remove("cible"));
  b.addEventListener("drop", (e) => {
    b.classList.remove("cible");
    if (!glisseRail || glisseRail === a.url) return;
    e.preventDefault();
    e.stopPropagation();
    const ordre = tous.map((x) => x.url).filter((u) => u !== glisseRail);
    ordre.splice(ordre.indexOf(a.url), 0, glisseRail);
    glisseRail = null;
    ipc({ m: "accesOrdre", urls: ordre });
  });
  return b;
}

/* Menu d'un acces du rail (rail deplie) : par-dessus les fils, comme les commandes du logo. */
function fermerMenuAccesRail() {
  const m = document.getElementById("menu-acces-rail");
  if (m) m.remove();
  document.removeEventListener("pointerdown", clicHorsMenuAcces, true);
  document.removeEventListener("keydown", echapMenuAcces, true);
  window.removeEventListener("blur", fermerMenuAccesRail);
}
function clicHorsMenuAcces(e) {
  const m = document.getElementById("menu-acces-rail");
  if (m && !m.contains(e.target)) fermerMenuAccesRail();
}
function echapMenuAcces(e) {
  if (e.key === "Escape") fermerMenuAccesRail();
}
function ouvrirMenuAccesRail(a, ancre) {
  fermerMenuAccesRail();
  fermerCommandesRail();
  const m = menuAcces(a, fermerMenuAccesRail);
  m.id = "menu-acces-rail";
  const r = ancre.getBoundingClientRect();
  m.style.top = Math.round(r.bottom + 6) + "px";
  document.getElementById("rail").appendChild(m);
  document.addEventListener("pointerdown", clicHorsMenuAcces, true);
  document.addEventListener("keydown", echapMenuAcces, true);
  window.addEventListener("blur", fermerMenuAccesRail);
}

/** Le menu d'un acces, commun au rail deplie et a la barre (rail replie). */
function menuAcces(a, fermer) {
  const m = elem("div", "menu-acces-rail");
  const tete = elem("div", "mar-tete");
  tete.appendChild(elem("b", null, a.titre));
  tete.appendChild(elem("span", null, a.url));
  m.appendChild(tete);
  const ligne = (texte, faire, classe) => {
    const b = elem("button", classe || "", texte);
    b.onclick = (e) => {
      e.stopPropagation();
      faire();
    };
    m.appendChild(b);
  };
  ligne("Ouvrir dans un nouvel onglet", () => {
    fermer();
    ipc({ m: "accesOuvrir", url: a.url, nouveau: true });
  });
  ligne("Modifier le nom ou l'adresse…", () => formulaireAccesRail(m, a, fermer));
  ligne("Retirer du rail (reste sur le Nouvel onglet)", () => {
    fermer();
    ipc({ m: "accesRail", url: a.url, rail: false });
  });
  ligne("Supprimer l'accès rapide", () => {
    fermer();
    ipc({ m: "accesRetirer", url: a.url });
  }, "rouge");
  return m;
}

function formulaireAccesRail(m, a, fermer = fermerMenuAccesRail) {
  m.textContent = "";
  const f = document.createElement("form");
  f.className = "mar-form";
  const champ = (libelle, valeur) => {
    const l = elem("label", null, libelle);
    const i = document.createElement("input");
    i.type = "text";
    i.spellcheck = false;
    i.value = valeur || "";
    l.appendChild(i);
    f.appendChild(l);
    return i;
  };
  const iNom = champ("Nom", a.titre);
  const iUrl = champ("Adresse", a.url);
  const boutons = elem("div", "mar-boutons");
  const annuler = elem("button", null, "Annuler");
  annuler.type = "button";
  annuler.onclick = fermer;
  const ok = elem("button", "ok", "Enregistrer");
  ok.type = "submit";
  boutons.appendChild(annuler);
  boutons.appendChild(ok);
  f.appendChild(boutons);
  f.onsubmit = (e) => {
    e.preventDefault();
    const url = iUrl.value.trim();
    if (!url) return iUrl.focus();
    ipc({ m: "accesEnregistrer", url, titre: iNom.value.trim(), groupe: a.groupe || "", rail: true, ancienne: a.url });
    fermer();
  };
  m.appendChild(f);
  iNom.focus();
  iNom.select();
  // Dans la barre, le formulaire n'a pas la hauteur du menu : la colonne de l'hote suit.
  if (surface === "barre") ajusterHauteur();
}

const TEINTES_ACCES = ["#ef4444", "#f59e0b", "#18bcf2", "#0f766e", "#3b82f6", "#22c55e", "#8b5cf6", "#e11d48", "#c2410c", "#0ea5e9", "#a855f7", "#14b8a6"];
function teinteAcces(texte) {
  let h = 0;
  for (const c of texte || "") h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return TEINTES_ACCES[h % TEINTES_ACCES.length];
}

/* ------------------------------------------------ ranger les groupes du rail

   Ranger un groupe, c'est deplacer `session.fils` : c'est la MEME liste qui ordonne les cartes du
   rail et les bandes de la trame, donc l'ordre tient d'un redemarrage a l'autre et les deux vues
   restent d'accord. Le geste est un glissement du pointeur sur la tete du groupe.

   Pourquoi le pointeur et pas le glisser-deposer HTML des onglets : sur les memes cartes, il
   faudrait distinguer un onglet d'un groupe au depot, et le glisser HTML n'existe pas au doigt.
   Rien n'est envoye pendant le mouvement : un seul message au relachement, l'hote reste seul
   juge de l'ordre. */
let rangeFil = null; // { id, x0, y0, actif } — le groupe saisi, tant qu'on ne l'a pas relache
let vientDeRanger = false; // avale le clic qui suit un glissement (rail replie : replier)

/** Ou tomberait le groupe lache a cette hauteur.
 *  `avant` = l'identifiant du groupe devant lequel le poser, 0 voulant dire « apres le dernier ». */
function cibleRangement(y) {
  const blocs = Array.from(document.querySelectorAll("#fils .fil"));
  if (!blocs.length) return null;
  for (const bloc of blocs) {
    const r = bloc.getBoundingClientRect();
    // La moitie haute d'une carte : devant elle. La moitie basse : on continue, donc derriere.
    if (y < r.top + r.height / 2) return { bloc, avant: Number(bloc.dataset.fil), apres: false };
  }
  const dernier = blocs[blocs.length - 1];
  return { bloc: dernier, avant: 0, apres: true };
}

function peindreRangement(cible) {
  for (const bloc of document.querySelectorAll("#fils .fil")) {
    bloc.classList.toggle("avant", !!cible && bloc === cible.bloc && !cible.apres);
    bloc.classList.toggle("apres", !!cible && bloc === cible.bloc && !!cible.apres);
  }
}

function saisirRangement(evenement, fil) {
  // Les commandes du groupe (replier, cloisonner, sceller, fermer, renommer) restent des clics.
  if (evenement.target.closest("button, input")) return;
  if (evenement.pointerType === "mouse" && evenement.button !== 0) return;
  // Capture du pointeur : sans elle, un relachement hors de la fenetre n'arrive jamais, le geste
  // resterait ouvert et le rail cesserait de se redessiner. `blur` est le second filet.
  try {
    evenement.currentTarget.setPointerCapture(evenement.pointerId);
  } catch (e) {
    /* capture impossible : le geste marche encore dans la fenetre */
  }
  vientDeRanger = false;
  rangeFil = { id: fil.id, x0: evenement.clientX, y0: evenement.clientY, actif: false };
}

function suivreRangement(evenement) {
  if (!rangeFil) return;
  if (!rangeFil.actif) {
    // Un seuil, sinon un simple appui sur la tete se lirait comme un rangement.
    if (Math.hypot(evenement.clientX - rangeFil.x0, evenement.clientY - rangeFil.y0) < 6) return;
    rangeFil.actif = true;
    const conteneur = document.getElementById("fils");
    if (conteneur) conteneur.classList.add("rangement");
    const pris = document.querySelector(`#fils .fil[data-fil="${rangeFil.id}"]`);
    if (pris) pris.classList.add("en-glissement");
  }
  peindreRangement(cibleRangement(evenement.clientY));
}

function relacherRangement(evenement) {
  const range = rangeFil;
  if (!range) return;
  rangeFil = null;
  const conteneur = document.getElementById("fils");
  if (conteneur) conteneur.classList.remove("rangement");
  for (const bloc of document.querySelectorAll("#fils .fil")) {
    bloc.classList.remove("en-glissement", "avant", "apres");
  }
  if (!range.actif) return; // simple appui : c'est un clic, laisse le faire son oeuvre
  vientDeRanger = true;
  const cible = cibleRangement(evenement.clientY);
  if (!cible) {
    if (etat) rendreRail(etat);
    return;
  }
  // Meme un depot sur sa propre place part : l'hote est seul juge, et il ne salira rien.
  ipc({ m: "filDeplacer", id: range.id, avant: cible.avant });
}

/** Geste interrompu (pointercancel) : on remet la carte en place sans rien demander a l'hote. */
function annulerRangement() {
  if (!rangeFil) return;
  rangeFil = null;
  const conteneur = document.getElementById("fils");
  if (conteneur) conteneur.classList.remove("rangement");
  for (const bloc of document.querySelectorAll("#fils .fil")) {
    bloc.classList.remove("en-glissement", "avant", "apres");
  }
  if (etat) rendreRail(etat);
}

function rendreRail(s) {
  rendreSuggestion(s);
  rendreBandeAcces(s);
  rendreOngletsEpingles(s);
  // Le compte de la revue vit sur le bouton du pied, en dehors des fils : il se rafraichit meme
  // quand la signature du rail n'a pas bouge.
  majCompteRevue(s);
  // Le rail replie fait 64 px : c'est la largeur, pas le reglage, qui dit ce que l'on voit
  // (une fenetre etroite replie aussi le rail).
  const btnRail = document.getElementById("btn-rail");
  if (btnRail) btnRail.title = window.innerWidth < 130 ? "Déplier le menu (Ctrl+B)" : "Replier le menu (Ctrl+B)";

  const conteneur = document.getElementById("fils");
  majBoutonRanger(s);
  // Vue Récents : l'ordre compte (il change à chaque onglet affiché), et l'âge affiché à la minute.
  // Rail replié (64 px) : pas de place pour une liste à plat, le rail habituel reste.
  const recents = vueRecents && window.innerWidth >= 130;
  const ordreRecents = recents
    ? ongletsRecents(s).map((o) => o.id + ":" + ageCourt(vuIlYA(o))).join(",")
    : "";
  const signature = signatureDuRail(s) + "#filtre:" + filtreRail + "#recents:" + ordreRecents;
  // Pendant un rangement, on ne reconstruit rien : la carte saisie doit survivre au geste. Les
  // poussees de l'hote (une toutes les 400 ms) sont rattrapees au relachement, parce que
  // `signatureRail` n'a pas ete mis a jour.
  // Pendant un renommage aussi : reconstruire effacerait le champ en cours de frappe (un titre
  // d'onglet qui change suffit). Le blur ou Entree rendent la main.
  if (rangeFil || document.querySelector("#fils input.saisie")) {
    rendreBudget();
    if (!document.getElementById("volet").hidden) rendreVolet(s);
    return;
  }
  if (signature === signatureRail && conteneur.childElementCount > 0) {
    // Rien de visible n'a change : on rafraichit seulement ce qui vit a cote du rail.
    rendreBudget();
    if (!document.getElementById("volet").hidden) rendreVolet(s);
    return;
  }
  signatureRail = signature;

  const defilement = conteneur.scrollTop;
  conteneur.textContent = "";

  const enAttente = s.onglets.filter((o) => o.rdv);
  // Les adresses ouvertes plusieurs fois : lu par `ligneOnglet` pour la marque « ×N ».
  occurrences = new Map();
  for (const o of s.onglets) occurrences.set(o.url, (occurrences.get(o.url) || 0) + 1);

  const mots = motsDuFiltre();
  let trouves = recents ? rendreRecents(conteneur, s, mots) : 0;
  for (const f of recents ? [] : s.fils) {
    // Les épinglés vivent dans leurs tuiles, en haut du rail, pas dans leur fil.
    const onglets = s.onglets.filter((o) => o.fil === f.id && !o.rdv && !o.epingle);
    if (!onglets.length) continue;
    // Filtre : les onglets qui correspondent (tous, sans filtre).
    const bons = mots.length ? new Set(onglets.filter((o) => ongletCorrespond(o, f.nom, mots)).map((o) => o.id)) : null;
    trouves += bons ? bons.size : 0;
    // Sous le filtre, un groupe sans trouvaille n'est pas dessiné du tout.
    if (bons && !bons.size) continue;

    // Un fil d'un seul onglet n'est pas une section : ni carte, ni bandeau, ni compteur — juste
    // la ligne de son onglet, a sa place (18 des 32 fils de Clement le 2026-12-04). Un fil
    // RENOMME A LA MAIN garde sa tete : ce nom est une decision, on ne l'efface pas.
    const seul = f.auto && onglets.length === 1;
    // Fil froid : **aucun de ses onglets n'a été ouvert depuis un jour**. Il se replie alors de
    // lui-même — le mecanisme existait deja, personne ne s'en servait (0 fil replie sur 32) —
    // ce qui donne la vue « ce qui vit » du rail.
    //
    // Pourquoi la date de visite et pas le palier de vitalite : la vitalite a une demi-vie de
    // 8 minutes, donc **tout** onglet non touche depuis une heure est « dormant ». Mesure du
    // 2026-12-04 sur le binaire : « Home LAB » (13 onglets, dernier affichage la veille au soir)
    // se repliait alors que Clement venait d'y travailler. Le seuil d'un jour est celui de la
    // maquette qu'il a validee (`docs/maquettes/rail-fils.html`).
    const vu = (o) => (o.derniereVisite == null ? Infinity : o.derniereVisite);
    // L'onglet AFFICHE ne se replie jamais sous les pieds : on ne cache pas la page qu'on regarde.
    const froid =
      onglets.length > 2 && !onglets.some((o) => o.actif) && Math.min(...onglets.map(vu)) > 24 * 3600;
    const autoReplie = froid && !f.replie && !ouvertsDeForce.has(f.id);
    // Sous le filtre : un groupe qui a des trouvailles s'ouvre, un groupe sans rien se ferme.
    const replie = bons ? false : f.replie || autoReplie;

    const bloc = elem(
      "div",
      "fil" +
        (seul ? " seul" : "") +
        (replie ? " replie" : "") +
        (f.cloison ? " cloisonne" : "") +
        (autoReplie ? " froid-auto" : ""),
    );
    bloc.dataset.fil = f.id;
    bloc.style.setProperty("--c", couleurFil(f));

    const tete = elem("div", "fil-tete");
    // Rail replie : le chevron est cache, la tete (pastille + nom) replie et deplie le fil.
    tete.onclick = () => {
      // Apres un glissement, un clic sur la tete ne doit pas replier le groupe par surprise.
      if (vientDeRanger) return;
      if (window.innerWidth < 130) basculerFil(f, autoReplie);
    };
    // Le nom d'abord : rail replie en style « trait », la bulle est le seul endroit ou il se lit.
    // Le nombre de sites y figure aussi : le bandeau est trop etroit pour une troisieme
    // information a cote de quatre boutons (mesure du 2026-12-04 : 107 px pour le nom, une
    // quinzaine de caracteres).
    const sites = new Set(onglets.map((o) => o.domaine).filter(Boolean)).size;
    tete.title =
      `${f.nom}` +
      (sites > 1 ? `\n${sites} sites différents` : "") +
      (autoReplie ? "\nTout froid — un clic le déplie" : "") +
      "\nGlisser pour ranger ce groupe";
    tete.addEventListener("pointerdown", (e) => saisirRangement(e, f));
    const chev = elem("button", "chev");
    chev.title = replie ? "Déplier" : "Replier";
    chev.appendChild(icone("chevron", "petit"));
    chev.onclick = (e) => {
      e.stopPropagation();
      basculerFil(f, autoReplie);
    };
    tete.appendChild(chev);

    const nom = elem("span", "fil-nom", f.nom);
    nom.title = "Double-clic pour renommer";
    tete.appendChild(nom);
    // Le double-clic s'ecoute sur la tete, pas sur le nom : `saisirRangement` capture le pointeur
    // sur la tete, et Chromium y renvoie alors click et dblclick — le nom ne les recevait jamais.
    tete.addEventListener("dblclick", (e) => {
      if (e.target.closest("button, input")) return;
      if (!nom.isConnected || window.innerWidth < 130) return; // rail replie : nom cache
      e.stopPropagation();
      renommerFil(f, nom);
    });

    tete.appendChild(
      bons && bons.size
        ? elem("span", "fil-compte sur", `${bons.size} / ${onglets.length}`)
        : elem("span", "fil-compte", `${onglets.length}`),
    );
    if (bons) surlignerTexte(nom, mots);

    const outils = elem("span", "fil-outils");
    // « + » du groupe : ouvrir un onglet DIRECTEMENT ici. Sans lui, le seul « + » (celui de la
    // tete du rail) tissait l'onglet neuf ailleurs et fabriquait un groupe de plus (demande de
    // Clement, 2026-11-26). Le fil est impose : aucun tissage, aucune surprise.
    const ajouter = elem("button", "ajouter-fil");
    // Titre a deux parties, comme les autres commandes du rail : l'action avant les deux-points,
    // l'explication apres (c'est ce que la bulle de Trame affiche en second).
    ajouter.title = `Nouvel onglet dans ce groupe : s'ajoute à la fin de « ${f.nom} », sans tissage`;
    ajouter.appendChild(icone("plus", "petit"));
    ajouter.onclick = (e) => {
      e.stopPropagation();
      ipc({ m: "nouvelOnglet", fil: f.id });
    };
    outils.appendChild(ajouter);
    const cloisonner = elem("button", f.cloison ? "on" : "");
    cloisonner.title = f.cloison
      ? "Décloisonner : rejoindre le profil principal (connexions et extensions partagées)"
      : "Cloisonner : connexions, cookies et extensions à part pour ce fil";
    cloisonner.appendChild(icone("bouclier", "petit"));
    cloisonner.onclick = (e) => {
      e.stopPropagation();
      ipc({ m: "filCloisonner", fil: f.id, actif: !f.cloison });
    };
    outils.appendChild(cloisonner);
    const sceller = elem("button");
    sceller.title = "Sceller ce fil en capsule";
    sceller.appendChild(icone("capsule", "petit"));
    sceller.onclick = (e) => {
      e.stopPropagation();
      ipc({ m: "sceller", fil: f.id });
    };
    outils.appendChild(sceller);
    const fermerFil = elem("button");
    fermerFil.title = "Fermer tous les onglets de ce fil";
    fermerFil.appendChild(icone("x", "petit"));
    fermerFil.onclick = (e) => {
      e.stopPropagation();
      ipc({ m: "filFermer", id: f.id });
    };
    outils.appendChild(fermerFil);
    tete.appendChild(outils);

    // Un fil d'un seul onglet n'est pas une section : sa tete n'est pas posee du tout.
    if (!seul) bloc.appendChild(tete);

    if (!replie) {
      const liste = elem("div", "fil-onglets");
      for (const o of onglets) {
        if (bons && !bons.has(o.id)) continue;
        const ligne = ligneOnglet(o);
        if (bons) {
          ligne.classList.add("trouve");
          surlignerTexte(ligne.querySelector(".titre"), mots);
          surlignerTexte(ligne.querySelector(".domaine"), mots);
        }
        liste.appendChild(ligne);
      }
      bloc.appendChild(liste);
    } else {
      bloc.appendChild(pileFil(f, onglets));
    }

    // depot : tisser un onglet dans ce fil
    bloc.addEventListener("dragover", (e) => {
      e.preventDefault();
      bloc.classList.add("survol-tissage");
    });
    bloc.addEventListener("dragleave", () => bloc.classList.remove("survol-tissage"));
    bloc.addEventListener("drop", (e) => {
      e.preventDefault();
      bloc.classList.remove("survol-tissage");
      const id = Number(e.dataTransfer.getData("text/plain"));
      if (id) ipc({ m: "tisser", onglet: id, fil: f.id });
    });

    conteneur.appendChild(bloc);
  }

  if (!s.fils.length) {
    conteneur.appendChild(elem("div", "vide", "Aucun fil. Ouvre un onglet pour commencer."));
  }
  if (mots.length) {
    if (!trouves) conteneur.appendChild(elem("div", "vide", `Aucun onglet ouvert ne contient « ${filtreRail.trim()} ».`));
    conteneur.appendChild(ligneAilleurs(filtreRail.trim()));
  }
  majCompteFiltre(trouves);
  // Onglets en rendez-vous : hors du rail, mais jamais perdus de vue.
  if (enAttente.length) {
    const attente = elem("button", "attente");
    attente.appendChild(icone("horloge", "petit"));
    attente.appendChild(
      elem("span", "", enAttente.length === 1 ? "1 onglet en rendez-vous" : `${enAttente.length} onglets en rendez-vous`)
    );
    attente.onclick = () => basculerVolet("rdv");
    conteneur.appendChild(attente);
  }

  conteneur.scrollTop = defilement;
  if (ongletAMontrer) {
    const ligne = conteneur.querySelector(`.onglet[data-onglet="${ongletAMontrer}"]`);
    const fil = ligne && ligne.closest(".fil");
    // Seulement une fois l'onglet dans son fil neuf (la poussée d'état suit le dépôt).
    if (fil && fil.querySelector(".fil-tete")) {
      ongletAMontrer = null;
      fil.scrollIntoView({ block: "nearest" });
      fil.classList.add("vient-de-naitre");
      setTimeout(() => fil.classList.remove("vient-de-naitre"), 1600);
      rendreBudget();
      return;
    }
  }
  if (mots.length) {
    marquerChoix(true);
    rendreBudget();
    return;
  }
  // L'onglet affiché vient-il de changer ? Si sa ligne est hors de vue, le rail l'amène à
  // l'écran. Sans cela, on sait qu'un onglet est ouvert mais pas où il est dans quatre écrans de
  // rail — et c'est exactement « je me situe mal » (2026-12-04).
  const ligneActive = conteneur.querySelector(".onglet.actif");
  const idActif = ligneActive ? ligneActive.dataset.onglet : null;
  if (ligneActive && idActif !== dernierActifVu) {
    const cadre = conteneur.getBoundingClientRect();
    const ligne = ligneActive.getBoundingClientRect();
    if (ligne.top < cadre.top || ligne.bottom > cadre.bottom) {
      conteneur.scrollTop += ligne.top - cadre.top - (cadre.height - ligne.height) / 2;
    }
  }
  dernierActifVu = idActif;
  rendreBudget();
  if (!document.getElementById("volet").hidden) rendreVolet(s);
}

function renommerFil(fil, span) {
  const champ = elem("input", "fil-nom saisie");
  champ.value = fil.nom;
  let annule = false;
  let fini = false;
  span.replaceWith(champ);
  champ.focus();
  champ.select();
  const terminer = (valider) => {
    // Retirer le champ declenche `blur`, qui rappelle terminer : une seule fois suffit.
    if (fini || !champ.isConnected) return;
    fini = true;
    const nouveau = champ.value.trim();
    const garder = valider && !annule && nouveau;
    // Le champ part d'abord : tant qu'il est la, rendreRail ne reconstruit pas le rail.
    if (garder) span.textContent = nouveau;
    champ.replaceWith(span);
    if (garder) ipc({ m: "filRenommer", id: fil.id, nom: nouveau });
    else if (etat) rendreRail(etat);
  };
  champ.onkeydown = (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      terminer(true);
    } else if (e.key === "Escape") {
      annule = true;
      terminer(false);
    }
  };
  champ.onblur = () => terminer(true);
}

let voletMode = "capsules";
function basculerVolet(mode) {
  const volet = document.getElementById("volet");
  volet.hidden = !volet.hidden && voletMode === mode ? true : false;
  voletMode = mode;
  if (!volet.hidden && etat) rendreVolet(etat);
}

function heure(ms) {
  const d = new Date(ms);
  const auj = new Date();
  const h = d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === auj.toDateString()) return h;
  const demain = new Date(auj.getFullYear(), auj.getMonth(), auj.getDate() + 1);
  if (d.toDateString() === demain.toDateString()) return "demain " + h;
  return d.toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" }) + " " + h;
}

function rendreVolet(s) {
  const corps = document.getElementById("volet-corps");
  corps.textContent = "";
  const titres = { rdv: "Rendez-vous", capsules: "Capsules", revue: "Revue" };
  document.getElementById("volet-titre").textContent = titres[voletMode] || "Capsules";
  if (voletMode === "revue") {
    rendreRevue(corps, s);
    return;
  }
  if (voletMode === "rdv") {
    const liste = s.onglets.filter((o) => o.rdv).sort((a, b) => a.rdv - b.rdv);
    if (!liste.length) {
      corps.appendChild(elem("div", "vide", "Aucun onglet en rendez-vous. Clic droit sur un onglet → Rendez-vous."));
      return;
    }
    for (const o of liste) {
      const item = elem("div", "capsule-item");
      item.appendChild(elem("div", "nom", o.titre || o.urlCourte));
      item.appendChild(elem("div", "chemin", "revient " + heure(o.rdv) + " · " + (o.domaine || "")));
      item.title = "Ouvrir maintenant";
      item.onclick = () => {
        ipc({ m: "rendezVousMaintenant", id: o.id });
        document.getElementById("volet").hidden = true;
      };
      corps.appendChild(item);
    }
    return;
  }
  if (!s.capsules.length) {
    corps.appendChild(
      elem(
        "div",
        "vide",
        "Aucune capsule. Une capsule scelle un fil entier (URL, titre, position de lecture) dans un fichier JSON que tu peux déplacer ou partager."
      )
    );
    return;
  }
  for (const c of s.capsules) {
    const item = elem("div", "capsule-item");
    item.appendChild(elem("div", "nom", c.nom));
    item.appendChild(elem("div", "chemin", c.chemin));
    item.onclick = () => {
      ipc({ m: "capsuleOuvrir", chemin: c.chemin });
      document.getElementById("volet").hidden = true;
    };
    corps.appendChild(item);
  }
}

/* =================================================================== REVUE
   « Fais le ménage » : la liste des onglets qu'on n'a pas ouverts depuis trois jours, groupés
   par fil, du plus oublié au plus récent — et trois gestes par onglet.

   Le principe du concept (jamais réorganiser d'autorité) est tenu : la revue **montre**, c'est
   Clément qui tranche. Rien ne se ferme sans un clic sur Fermer.
   Demande du 2026-12-04 : « de temps en temps faut que j'aille faire un tour et je ferme plein
   de fenêtres, plein d'onglets » — trente croix à la main, remplacées par une liste courte. */
const REVUE_SEUIL = 3 * 86400; // trois jours, en secondes
/* « Je garde » : l'onglet quitte la liste pour la session, sans que rien ne soit touche. Ce n'est
   PAS un reglage — un reglage demanderait de rouvrir les réglages pour revenir dessus. */
let revueGardes = new Set();
/* Au-dela, la date de visite ne veut plus rien dire (onglet jamais affiche, champ a zero). */
const REVUE_INFINI = 10 * 365 * 86400;

function ongletsDeLaRevue(s) {
  return (s.onglets || [])
    .filter((o) => !o.rdv && !o.epingle && !revueGardes.has(o.id))
    .filter((o) => (o.derniereVisite == null ? REVUE_INFINI : o.derniereVisite) >= REVUE_SEUIL);
}

/** « il y a 4 jours », « il y a 3 semaines », « jamais ouvert ». */
function ageLisible(secondes) {
  if (secondes >= REVUE_INFINI) return "jamais ouvert";
  const j = Math.floor(secondes / 86400);
  if (j < 1) return "aujourd'hui";
  if (j === 1) return "il y a 1 jour";
  if (j < 14) return `il y a ${j} jours`;
  if (j < 60) return `il y a ${Math.floor(j / 7)} semaines`;
  return `il y a ${Math.floor(j / 30)} mois`;
}

/** Le compte de la revue, sur le bouton du pied : il ne s'affiche que s'il y a quelque chose. */
function majCompteRevue(s) {
  const b = document.getElementById("revue-compte");
  if (!b || !s) return;
  const n = ongletsDeLaRevue(s).length;
  b.textContent = String(n);
  b.hidden = n === 0;
  const btn = document.getElementById("btn-revue");
  if (btn) {
    btn.title =
      n === 0
        ? "Revue : aucun onglet laissé de côté depuis 3 jours"
        : `Revue : ${n} onglet(s) que tu n'as pas ouverts depuis 3 jours — à garder ou à fermer, d'un clic`;
  }
  rappelHebdoRevue(s);
}

/* Rappel de la revue, une fois par semaine au plus (plan n°2, point 7) : un petit message en bas
   du rail, « N onglets pas ouverts depuis une semaine », avec un bouton qui ouvre la revue. Il ne
   ferme rien et ne revient pas avant sept jours, qu'on clique ou non. Jamais dans la première
   minute (le démarrage a déjà assez à dire), jamais rail replié (le message n'y est pas visible :
   le rappel attend alors qu'on le déplie). */
const CLE_RAPPEL_REVUE = "trame.revue.rappel";
const RAPPEL_REVUE_MS = 7 * 86400 * 1000;
const RAPPEL_REVUE_AGE = 7 * 86400; // secondes : pas ouvert depuis une semaine
const OUVERTURE_RAIL = Date.now();
// Le rail ne se redessine que quand l'état change : sans ce passage, une session calme ne verrait
// jamais le rappel.
setInterval(() => etat && rappelHebdoRevue(etat), 61000);
function rappelHebdoRevue(s) {
  const maintenant = Date.now();
  if (maintenant - OUVERTURE_RAIL < 60000) return;
  const dernier = lireNombre(CLE_RAPPEL_REVUE);
  if (dernier && maintenant - dernier < RAPPEL_REVUE_MS) return;
  const zone = document.getElementById("ranger-defaire");
  if (!zone || !zone.hidden) return; // un autre message est affiché : on repassera
  const n = ongletsDeLaRevue(s).filter((o) => (o.derniereVisite == null ? REVUE_INFINI : o.derniereVisite) >= RAPPEL_REVUE_AGE).length;
  if (n === 0) return;
  const volet = document.getElementById("volet");
  if (volet && !volet.hidden && voletMode === "revue") return;
  document.getElementById("ranger-defaire-txt").textContent =
    n === 1 ? "1 onglet pas ouvert depuis une semaine." : `${n} onglets pas ouverts depuis une semaine.`;
  const btn = document.getElementById("ranger-defaire-btn");
  btn.textContent = "Revue";
  btn.hidden = false;
  zone.hidden = false;
  if (!zone.offsetParent) {
    // Rail replié : rien n'est visible, on ne compte pas ce rappel.
    zone.hidden = true;
    btn.textContent = "Défaire";
    return;
  }
  ecrireNombre(CLE_RAPPEL_REVUE, maintenant);
  clearTimeout(minuterieDefaire);
  clearTimeout(minuterieToastRail);
  const fermer = () => {
    clearTimeout(minuterieDefaire);
    zone.hidden = true;
    btn.textContent = "Défaire";
  };
  minuterieDefaire = setTimeout(fermer, 20000);
  btn.onclick = () => {
    fermer();
    basculerVolet("revue");
  };
}

function rendreRevue(corps, s) {
  const vieux = ongletsDeLaRevue(s);
  if (!vieux.length) {
    corps.appendChild(
      elem("div", "vide", "Rien à ranger : aucun onglet n'est resté fermé trois jours. C'est la revue qui te le dit, pas une impression.")
    );
    return;
  }
  const parFil = new Map();
  for (const o of vieux) {
    if (!parFil.has(o.fil)) parFil.set(o.fil, []);
    parFil.get(o.fil).push(o);
  }
  // Du plus oublié au plus récent : la premiere ligne est la decision qui rapporte le plus.
  const groupes = [...parFil.entries()]
    .map(([id, liste]) => {
      const f = (s.fils || []).find((x) => x.id === id) || { id, nom: "Sans fil" };
      const tous = (s.onglets || []).filter((o) => o.fil === id && !o.rdv);
      return { fil: f, liste, complet: liste.length === tous.length, total: tous.length };
    })
    .sort((a, b) => Math.max(...b.liste.map((o) => o.derniereVisite)) - Math.max(...a.liste.map((o) => o.derniereVisite)));

  corps.appendChild(
    elem(
      "div",
      "revue-aide",
      `${vieux.length === 1 ? "1 onglet" : vieux.length + " onglets"} sur ${(s.onglets || []).length} n'${vieux.length === 1 ? "a" : "ont"} pas été ouverts depuis 3 jours. « Garder » les sort de cette liste ; rien d'autre n'est touché.`
    )
  );

  for (const g of groupes) {
    const bloc = elem("div", "revue-groupe");
    const tete = elem("div", "revue-tete");
    tete.appendChild(elem("span", "revue-nom", g.fil.nom));
    tete.appendChild(
      elem("span", "revue-info", g.complet ? `${g.liste.length}` : `${g.liste.length} sur ${g.total}`)
    );
    bloc.appendChild(tete);

    for (const o of g.liste.sort((a, b) => b.derniereVisite - a.derniereVisite)) {
      const ligne = elem("div", "revue-ligne" + (o.actif ? " affiche" : ""));
      const txt = elem("div", "revue-txt");
      txt.appendChild(elem("div", "revue-titre", o.titre || o.urlCourte || "Sans titre"));
      // Celui qu'on regarde en ce moment le dit : la revue ne doit pas faire fermer la page
      // ouverte par inadvertance.
      txt.appendChild(
        elem(
          "div",
          "revue-age",
          (o.actif ? "affiché maintenant · " : "") + ageLisible(o.derniereVisite) + (o.domaine ? " · " + o.domaine : "")
        )
      );
      ligne.appendChild(txt);
      const garder = elem("button", "revue-bouton", "garder");
      garder.title = "Laisser cet onglet où il est ; il sort de la revue jusqu'au prochain démarrage";
      garder.onclick = (e) => {
        e.stopPropagation();
        revueGardes.add(o.id);
        majCompteRevue(etat);
        rendreVolet(etat);
      };
      ligne.appendChild(garder);
      const fermer = elem("button", "revue-bouton rouge", "fermer");
      fermer.title = "Fermer cet onglet";
      fermer.onclick = (e) => {
        e.stopPropagation();
        ipc({ m: "fermer", id: o.id });
      };
      ligne.appendChild(fermer);
      ligne.title = "Cliquer la ligne pour ouvrir l'onglet et juger sur pièce";
      txt.onclick = () => ipc({ m: "activer", id: o.id });
      bloc.appendChild(ligne);
    }

    // Le geste par paquet n'est propose que si TOUT le fil est dans la liste : sceller un fil
    // emporte tous ses onglets, et fermer un fil aussi. Sur un fil a moitie vivant, ce serait
    // une surprise.
    if (g.complet) {
      const actions = elem("div", "revue-actions");
      const sceller = elem("button", "revue-bouton", "sceller le fil");
      sceller.title = `Sceller « ${g.fil.nom} » en capsule : les ${g.total} onglets partent dans un fichier, et reviennent d'un clic`;
      sceller.onclick = () => ipc({ m: "sceller", fil: g.fil.id });
      actions.appendChild(sceller);
      const tout = elem("button", "revue-bouton rouge", g.total === 1 ? "fermer l'onglet" : `fermer les ${g.total}`);
      tout.title = `Fermer les ${g.total} onglets de « ${g.fil.nom} »`;
      tout.onclick = () => ipc({ m: "filFermer", id: g.fil.id });
      actions.appendChild(tout);
      bloc.appendChild(actions);
    }
    corps.appendChild(bloc);
  }
}



/* =================================================================== BARRE */

let rid = 0;
let items = [];
let selection = -1;
let extensionsVisibles = false;
let pageVisible = false;
/** `{ y, h }` quand le menu de la page vient d'un clic droit sur un onglet du rail. */
let ancreMenu = null;
let commandesVisibles = false;
let calqueVisible = false;
let calqueOuvertA = 0;
let signaturePage = "";
let lecturesAttendues = false;
let panneauOuvert = false;
// Signatures de rendu : une poussee d'etat qui ne change rien ne doit rien reconstruire.
// Sans cela, chaque defilement de page (une poussee toutes les 400 ms) reconstruisait tout le
// rail — dizaines de noeuds, favicons recharges — et le CPU du moteur suivait.
let signatureRail = "";
let signaturePuces = "";
/* Fils replies d'office (tous leurs onglets froids) que Clement a deplies a la main : le pli
   automatique doit se refermer au redemarrage, pas devenir un reglage. */
let ouvertsDeForce = new Set();
/* Dernier onglet affiche dont le rail a tenu compte : sert a ne recentrer le rail que quand
   l'onglet affiche CHANGE, jamais a chaque poussee d'etat. */
let dernierActifVu = null;

function champ() {
  return document.getElementById("couture");
}

function ouvrirPanneau() {
  // Tout autre contenu du panneau remplace le calque des raccourcis.
  calqueVisible = false;
  document.getElementById("calque-raccourcis").hidden = true;
  if (!panneauOuvert) {
    panneauOuvert = true;
    ipc({ m: "panneau", open: true });
    // Ce message sans zone EFFACE la zone cote hote, qui replafonne alors la barre a 72 % de la
    // fenetre. La mesure qui suit doit donc toujours partir, meme identique a celle d'avant la
    // fermeture : sans cela, rouvrir le meme menu le coupait net a mi-hauteur (2026-11-23, 0.4.57).
    derniereHauteur = 0;
    derniereCle = "";
    document.getElementById("panneau").hidden = false;
    // Pas de requete ici : c'est la saisie (focus, frappe) qui la declenche. Sans cela,
    // cliquer sur ◇ affichait la liste des extensions puis la remplacait aussitot par des
    // resultats de recherche, sans que l'utilisateur ait rien tape.
  }
  // TOUJOURS remesurer, meme si le panneau est deja ouvert : un second clic droit change le
  // contenu (un autre onglet, donc d'autres lignes), et garder la hauteur de la fois precedente
  // laissait la barre trop courte — le menu se dessinait hors de la webview (2026-11-23).
  ajusterHauteur();
}

function fermerPanneau() {
  // La fenetre d'un favori enregistre ce qui a ete tape, quelle que soit la facon de la quitter
  // (Entree, clic dans la page, autre menu) — sauf Echap et « Supprimer », qui l'ont videe.
  if (carteFavoriOuverte) {
    const c = carteFavoriOuverte;
    carteFavoriOuverte = null;
    c.enregistrer();
  }
  if (!panneauOuvert) return;
  panneauOuvert = false;
  ipc({ m: "panneau", open: false });
  document.getElementById("panneau").hidden = true;
  document.getElementById("extensions").hidden = true;
  document.getElementById("menu-page").hidden = true;
  document.getElementById("menu-commandes").hidden = true;
  document.getElementById("calque-raccourcis").hidden = true;
  extensionsVisibles = false;
  pageVisible = false;
  commandesVisibles = false;
  calqueVisible = false;
  champ().blur();
}

function demander() {
  const q = champ().value.trim();
  rid += 1;
  ipc({ m: "requete", rid, q });
}

/** Demande a l'hote une hauteur de panneau qui epouse le contenu affiche.
 *  Une hauteur fixe laissait un grand bloc vide sous une liste courte. */
let derniereHauteur = 0;
let derniereCle = "";
let minuteurHauteur = null;
function ajusterHauteur() {
  clearTimeout(minuteurHauteur);
  minuteurHauteur = setTimeout(() => {
    if (!panneauOuvert) return;
    const ligne = document.querySelector(".barre-ligne");
    const extbar = document.getElementById("extbar");
    const hLigne = ligne ? ligne.getBoundingClientRect().height : 45;
    const hExt = extbar && !extbar.hidden ? extbar.getBoundingClientRect().height : 0;
    // Hauteur NATURELLE du contenu : la zone est etiree (`flex: 1`), donc son `scrollHeight`
    // vaut au moins la hauteur deja accordee — le panneau ne retrecissait jamais, et une liste
    // courte laissait une bande vide sous elle.
    const naturelle = (zone) => {
      const dernier = zone.lastElementChild;
      if (!dernier) return zone.scrollHeight;
      const style = getComputedStyle(zone);
      const bas = dernier.getBoundingClientRect().bottom - zone.getBoundingClientRect().top + zone.scrollTop;
      return Math.ceil(bas + parseFloat(style.paddingBottom || "0"));
    };
    let hContenu = 0;
    for (const zone of [
      document.getElementById("resultats"),
      document.getElementById("extensions"),
      document.getElementById("menu-page"),
      document.getElementById("menu-commandes"),
      document.getElementById("calque-raccourcis"),
    ]) {
      if (zone && !zone.hidden) hContenu = Math.max(hContenu, naturelle(zone));
    }
    const total = Math.ceil(hLigne + hExt + hContenu + 8);
    // Menu des extensions : sa colonne, pour que la barre ne recouvre de la page que ce qu'il
    // occupe. Resultats de la Couture : toute la largeur.
    const colonne = extensionsVisibles
      ? document.querySelector("#extensions .menu-colonne")
      : pageVisible
        ? document.querySelector("#menu-page .menu-colonne")
        : commandesVisibles
          ? document.querySelector("#menu-commandes .menu-colonne, #menu-commandes .menu-acces-rail")
          : null;
    const r = colonne ? colonne.getBoundingClientRect() : null;
    const zone = r ? { x: Math.floor(r.left), l: Math.ceil(r.width) } : null;
    // Menu pose a la hauteur d'un onglet (ou d'un acces du rail replie) : la barre ne couvre que
    // lui, pas la bande au-dessus.
    if (zone && ((pageVisible && ancreMenu) || (commandesVisibles && ancreAcces))) zone.y = Math.floor(r.top);
    const cle = `${total}|${zone ? zone.x + ":" + zone.l + ":" + (zone.y || 0) : "-"}`;
    if (Math.abs(total - derniereHauteur) < 4 && cle === derniereCle) return;
    derniereHauteur = total;
    derniereCle = cle;
    ipc({ m: "panneau", open: true, hauteur: total, zone });
  }, 30);
}

function recevoirResultats(r) {
  if (r.rid !== rid) return; // reponse perimee
  items = r.items || [];
  selection = items.length ? 0 : -1;
  lecturesAttendues = /^\s*\?/.test(r.q || "");
  extensionsVisibles = false;
  pageVisible = false;
  commandesVisibles = false;
  document.getElementById("extensions").hidden = true;
  document.getElementById("menu-page").hidden = true;
  document.getElementById("menu-commandes").hidden = true;
  document.getElementById("resultats").hidden = false;
  rendreResultats();
}

/** Met a jour la surbrillance SANS reconstruire la liste.
 *  Reconstruire au survol detruisait l'element sous la souris : le clic (qui exige
 *  enfoncement et relachement sur le MEME noeud) ne se declenchait jamais. Constate a l'usage. */
function surligner() {
  const lignes = document.querySelectorAll("#resultats .resultat");
  lignes.forEach((el, index) => el.classList.toggle("sur", index === selection));
}

function rendreResultats() {
  const zone = document.getElementById("resultats");
  zone.textContent = "";
  if (!items.length) {
    zone.appendChild(
      elem(
        "div",
        "vide",
        lecturesAttendues
          ? "Recherche dans ce que vous avez lu…"
          : !champ().value.trim()
            ? "Tapez une adresse, un onglet ou un fil. Les commandes : « > », ou clic droit sur le logo."
            : "Rien trouvé. Entrée ouvre la saisie comme une adresse."
      )
    );
    ajusterHauteur();
    return;
  }
  items.forEach((item, index) => {
    const ligne = elem("div", "resultat" + (index === selection ? " sur" : ""));
    const libelles = { "onglet-endormi": "veille", lecture: "lu" };
    const genre = elem("span", "genre " + item.genre, libelles[item.genre] || item.genre);
    ligne.appendChild(genre);
    const corps = elem("div", "corps");
    corps.appendChild(elem("div", "t", item.titre));
    corps.appendChild(elem("div", "s", item.sousTitre));
    ligne.appendChild(corps);
    // Une fiche de la Notice : Entree (ou clic) ouvre la fiche, « Faire » le fait tout de suite.
    if (item.genre === "aide") {
      ligne.classList.add("aide");
      const a = item.action || {};
      if (a.commande) {
        const faire = elem("button", "faire", "Faire");
        faire.title = a.faire || "Le faire maintenant";
        const lancerFaire = (e) => {
          e.stopPropagation();
          e.preventDefault();
          ipc({ m: "ouvrir", action: { type: "commande", id: a.commande } });
          fermerPanneau();
        };
        faire.onpointerdown = (e) => { if (e.button === 0) lancerFaire(e); };
        faire.onclick = (e) => e.stopPropagation();
        ligne.appendChild(faire);
      }
    }
    ligne.onmouseenter = () => {
      selection = index;
      surligner();
    };
    // On lance des l'enfoncement : meme si un rafraichissement d'etat remplace le noeud
    // entre l'enfoncement et le relachement, l'action est deja partie. Le garde-fou
    // empeche une double execution si le clic arrive aussi.
    let dernier = 0;
    const lancer = (e) => {
      const maintenant = Date.now();
      if (maintenant - dernier < 400) return;
      dernier = maintenant;
      ouvrir(item, mode(e));
    };
    ligne.onpointerdown = (evenement) => {
      if (evenement.button === 0) lancer(evenement);
    };
    ligne.onclick = lancer;
    zone.appendChild(ligne);
  });
  ajusterHauteur();
}

/** L'icone d'une extension Chrome : son image si elle en a une, sinon son initiale. */
function iconeExtension(e, classe) {
  const boite = elem("span", classe);
  const initiale = () => {
    boite.textContent = (e.nom || "?").trim().charAt(0).toUpperCase();
    boite.classList.add("initiale");
  };
  if (e.icone) {
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.src = e.icone;
    img.onerror = () => {
      img.remove();
      initiale();
    };
    boite.appendChild(img);
  } else {
    initiale();
  }
  return boite;
}

/** Ce que l'extension fait maintenant, en clair. */
function etatExtension(e) {
  if (!e.valide) return { txt: "Manifeste illisible", genre: "mal" };
  if (!e.actif) return { txt: "Désactivée" + cout(e, " · coûtait "), genre: "off" };
  if (e.chargee === false) return { txt: "Pas encore chargée — redémarrez Trame", genre: "mal" };
  return { txt: "Active" + cout(e, " · "), genre: "on" };
}

/** Ce que coute une extension, quand c'est mesure : direct, ou par difference a l'allumage. */
function cout(e, prefixe) {
  if (typeof e.coutMo !== "number") return "";
  return `${prefixe}${Math.round(e.coutMo)} Mo${e.coutDirect ? "" : " (mesuré à l'allumage)"}`;
}

/** Bouton d'action du menu (sans reconstruction perdue : l'action part au contact). */
function actionMenu(classe, titre, message, contenu) {
  const b = elem("button", classe);
  b.title = titre;
  if (contenu) b.appendChild(contenu);
  b.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    ipc(message);
    // Ouvrir quelque chose referme le menu ; epingler ou basculer le laisse ouvert, comme
    // dans Chrome, pour enchainer plusieurs reglages.
    if (
      [
        "nouvelOnglet", "chromePopup", "ouvrirReglages", "imprimer", "chercherPage", "guetPoser",
        "guetOuvrir", "rendezVous", "coteAvec", "coteFermer", "coteInverser", "lectureExclure",
        "endormir", "reveillerFond", "recharger", "tisser",
      ].includes(message.m)
    )
      fermerPanneau();
  });
  return b;
}

let signatureMenu = "";

/** La cloison du fil de l'onglet affiche, s'il est cloisonne. */
function cloisonActive(s) {
  const fil = (s.fils || []).find((f) => f.id === s.filActif);
  return fil && fil.cloison ? { fil: fil.id, nom: fil.nom, extensions: fil.cloison.extensions || [] } : null;
}

/** Une ligne du menu dans un fil cloisonne : l'interrupteur dit « dans ce fil », pas « partout ». */
function ligneCloison(e, cloison, epinglees, s) {
  const dedans = cloison.extensions.includes(e.id);
  const epinglee = epinglees.includes(e.id);
  const ouverte = s.panneauExtension === e.id;
  const ligne = elem("div", "menu-ligne" + (dedans ? "" : " off") + (ouverte ? " ouverte" : ""));
  const principal = actionMenu(
    "menu-principal",
    dedans && e.popup ? `Ouvrir ${e.nom}` : dedans && e.clic ? `Lancer ${e.nom} sur cette page` : dedans ? `${e.nom} n'a pas de fenêtre d'action` : `Activer ${e.nom} dans ce fil`,
    dedans && (e.popup || e.clic)
      ? { m: "chromePopup", id: e.id }
      : { m: "cloisonExtension", fil: cloison.fil, id: e.id, actif: !dedans }
  );
  principal.appendChild(iconeExtension(e, "menu-icone"));
  const corps = elem("span", "corps");
  corps.appendChild(elem("span", "n", e.nom));
  corps.appendChild(
    elem("span", "d " + (dedans ? "etat-on" : ""), dedans ? "Active dans ce fil" : e.actif ? "Active ailleurs, pas ici" : "Pas dans ce fil")
  );
  principal.appendChild(corps);
  ligne.appendChild(principal);
  if (dedans) {
    ligne.appendChild(
      actionMenu(
        "menu-epingle" + (epinglee ? " on" : ""),
        epinglee ? "Retirer de la barre d'outils" : "Épingler dans la barre d'outils",
        { m: "chromeEpingler", id: e.id },
        icone("pin", "petit")
      )
    );
  }
  ligne.appendChild(
    actionMenu(
      "bascule" + (dedans ? " on" : ""),
      dedans ? "Retirer de ce fil (tout de suite)" : "Activer dans ce fil (tout de suite)",
      { m: "cloisonExtension", fil: cloison.fil, id: e.id, actif: !dedans }
    )
  );
  return ligne;
}

/** Le menu des extensions (bouton puzzle) : comme celui de Chrome, une ligne par extension,
 *  un clic ouvre sa fenetre d'action, l'epingle la met dans la barre, l'interrupteur l'allume
 *  ou l'eteint — tout prend effet tout de suite. */
function rendreExtensions(s) {
  const zone = document.getElementById("extensions");
  document.getElementById("resultats").hidden = true;
  document.getElementById("menu-commandes").hidden = true;
  commandesVisibles = false;
  zone.hidden = false;
  extensionsVisibles = true;

  const chrome = s.extensionsChrome || [];
  const epinglees = s.extensionsEpinglees || [];
  const installations = s.installations || [];
  // Une poussee d'etat qui ne change rien ne reconstruit rien : sinon un clic dont le
  // relachement tombe pendant la reconstruction est perdu.
  const cloison = cloisonActive(s);
  const signature = JSON.stringify([
    cloison,
    Math.round((s.budget && s.budget.extensionsMo) || 0),
    chrome.map((e) => [e.id, e.nom, e.actif, e.chargee, e.icone, e.popup, e.clic, e.valide, Math.round(e.coutMo || 0)]),
    epinglees,
    installations,
    s.panneauExtension,
    (s.extensions || []).map((e) => [e.id, e.nom, e.active]),
  ]);
  if (signature === signatureMenu && zone.childElementCount) {
    ajusterHauteur();
    return;
  }
  signatureMenu = signature;
  zone.textContent = "";
  // Une seule colonne, bordee : c'est elle que la barre decoupe pour se poser sur la page.
  const colonne = elem("div", "menu-colonne");
  zone.appendChild(colonne);

  const b = s.budget || {};
  const tete = elem("div", "menu-tete");
  if (cloison) {
    const titre = elem("span", "menu-titre");
    titre.appendChild(icone("bouclier", "petit"));
    titre.appendChild(elem("span", "", `Extensions de « ${cloison.nom} »`));
    titre.classList.add("cloison");
    tete.appendChild(titre);
  } else {
    tete.appendChild(elem("span", "menu-titre", "Extensions"));
  }
  tete.appendChild(
    actionMenu("menu-lien", "Ouvrir le Chrome Web Store dans un nouvel onglet", {
      m: "nouvelOnglet",
      url: "https://chromewebstore.google.com/category/extensions?hl=fr",
    }, (() => {
      const f = document.createDocumentFragment();
      f.appendChild(elem("span", "", "Chrome Web Store"));
      f.appendChild(icone("external", "petit"));
      return f;
    })())
  );
  colonne.appendChild(tete);
  if (!cloison && b.extensionsProcessus) {
    colonne.appendChild(
      elem(
        "div",
        "menu-cout",
        `Les extensions Chrome occupent ${Math.round(b.extensionsMo)} Mo (${b.extensionsProcessus} processus).`
      )
    );
  }

  for (const libelle of installations) {
    const ligne = elem("div", "menu-ligne installation");
    ligne.appendChild(elem("span", "menu-icone tourne"));
    const corps = elem("div", "corps");
    corps.appendChild(elem("div", "n", "Installation en cours…"));
    corps.appendChild(elem("div", "d", libelle));
    ligne.appendChild(corps);
    colonne.appendChild(ligne);
  }

  if (!chrome.length && !installations.length) {
    colonne.appendChild(
      elem(
        "div",
        "vide menu-vide",
        "Aucune extension Chrome. Ouvrez une fiche du Chrome Web Store et cliquez « Ajouter à Chrome » : Trame l'installe et l'active aussitôt."
      )
    );
  }

  if (cloison) {
    colonne.appendChild(
      elem(
        "div",
        "vide menu-vide",
        "Fil cloisonné : ses connexions et ses extensions sont à part. Allumez ici celles qu'il doit avoir — elles ne tournent que dans ce fil."
      )
    );
    for (const e of chrome.filter((x) => x.valide)) colonne.appendChild(ligneCloison(e, cloison, epinglees, s));
  }

  for (const e of cloison ? [] : chrome) {
    const etat = etatExtension(e);
    const epinglee = epinglees.includes(e.id);
    const ouverte = s.panneauExtension === e.id;
    const ligne = elem("div", "menu-ligne" + (e.actif ? "" : " off") + (ouverte ? " ouverte" : ""));

    // Icone + nom : ouvre la fenetre d'action, comme un clic sur l'extension dans Chrome.
    const principal = actionMenu(
      "menu-principal",
      e.popup && e.actif ? `Ouvrir ${e.nom}` : e.clic && e.actif ? `Lancer ${e.nom} sur cette page` : e.actif ? `${e.nom} n'a pas de fenêtre d'action` : `${e.nom} est désactivée`,
      (e.popup || e.clic) && e.actif ? { m: "chromePopup", id: e.id } : { m: "ouvrirReglages" }
    );
    principal.appendChild(iconeExtension(e, "menu-icone"));
    const corps = elem("span", "corps");
    corps.appendChild(elem("span", "n", e.nom));
    corps.appendChild(elem("span", "d etat-" + etat.genre, etat.txt));
    principal.appendChild(corps);
    ligne.appendChild(principal);

    if (e.actif) {
      ligne.appendChild(
        actionMenu(
          "menu-epingle" + (epinglee ? " on" : ""),
          epinglee ? "Retirer de la barre d'outils" : "Épingler dans la barre d'outils",
          { m: "chromeEpingler", id: e.id },
          icone("pin", "petit")
        )
      );
    }
    const bascule = actionMenu(
      "bascule" + (e.actif ? " on" : ""),
      e.actif ? "Désactiver (prend effet tout de suite)" : "Activer (prend effet tout de suite)",
      { m: e.actif ? "chromeDesactiver" : "chromeReactiver", id: e.id }
    );
    ligne.appendChild(bascule);
    colonne.appendChild(ligne);
  }

  // Les extensions maison, plus bas : meme interrupteur, meme effet immediat.
  const maison = s.extensions || [];
  if (maison.length) {
    colonne.appendChild(elem("div", "menu-section", "Extensions Trame"));
    for (const e of maison) {
      const ligne = elem("div", "menu-ligne" + (e.active ? "" : " off"));
      const principal = elem("span", "menu-principal statique");
      const pastille = elem("span", "menu-icone initiale maison", (e.nom || "?").trim().charAt(0).toUpperCase());
      if (e.accent) pastille.style.background = e.accent;
      principal.appendChild(pastille);
      const corps = elem("span", "corps");
      corps.appendChild(elem("span", "n", e.nom));
      corps.appendChild(elem("span", "d", e.description || (e.motifs || []).join("  ")));
      principal.appendChild(corps);
      principal.title = `${e.nom}${e.version ? " v" + e.version : ""}\n${(e.motifs || []).join("  ")}`;
      ligne.appendChild(principal);
      ligne.appendChild(
        actionMenu(
          "bascule" + (e.active ? " on" : ""),
          e.active ? "Désactiver" : "Activer",
          { m: "extensionBasculer", id: e.id, actif: !e.active }
        )
      );
      colonne.appendChild(ligne);
    }
  }

  const pied = elem("div", "menu-pied");
  if (cloison) {
    const sortir = actionMenu(
      "menu-bouton",
      "Rejoindre le profil principal : connexions et extensions partagées avec les autres fils",
      { m: "filCloisonner", fil: cloison.fil, actif: false }
    );
    sortir.appendChild(icone("bouclier", "petit"));
    sortir.appendChild(elem("span", "", "Décloisonner ce fil"));
    pied.appendChild(sortir);
  }
  const gerer = actionMenu("menu-bouton", "Installer, mettre à jour, retirer", { m: "ouvrirReglages" });
  gerer.appendChild(icone("sliders", "petit"));
  gerer.appendChild(elem("span", "", "Gérer les extensions"));
  pied.appendChild(gerer);
  colonne.appendChild(pied);
  ajusterHauteur();
}

let signatureEpingles = "";

function rendreEpingles(s) {
  const zone = document.getElementById("pin-chips");
  if (!zone) return 0;
  const ids = s.extensionsEpinglees || [];
  const toutes = s.extensionsChrome || [];
  // Dans un fil cloisonne, ce sont les extensions de la cloison qui comptent, pas celles du
  // profil principal : une extension coupee partout ailleurs peut tourner ici.
  const cloison = cloisonActive(s);
  const liste = ids
    .map((id) => toutes.find((e) => e.id === id))
    .filter((e) => e && (cloison ? e.valide && cloison.extensions.includes(e.id) : e.actif));
  // Chaque poussee d'etat reconstruisait les puces : un clic dont le relachement tombait
  // pendant la reconstruction etait perdu. On ne reconstruit que si l'affichage change.
  const signature = liste
    .map((e) => `${e.id}|${e.nom}|${e.version || ""}|${e.icone || ""}|${s.panneauExtension === e.id}`)
    .join("§") + (cloison ? "#C" + cloison.fil : "");
  zone.hidden = !liste.length;
  if (signature === signatureEpingles && zone.childElementCount === liste.length) {
    return liste.length;
  }
  signatureEpingles = signature;
  zone.textContent = "";
  for (const e of liste) {
    const ouvert = s.panneauExtension === e.id;
    const chip = elem("button", "pin-chip" + (ouvert ? " on" : ""));
    chip.appendChild(iconeExtension(e, "pastille"));
    chip.title =
      `${e.nom}${e.version ? " v" + e.version : ""}\n` +
      (e.popup
        ? ouvert
          ? "Cliquer pour refermer"
          : "Cliquer pour ouvrir"
        : e.clic
          ? "Cliquer pour la lancer sur cette page"
          : "Cette extension n'a pas de fenêtre d'action");
    // `pointerdown` et non `click` : l'action part au contact, sans dependre du relachement.
    chip.addEventListener("pointerdown", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      ipc({ m: "chromePopup", id: e.id });
    });
    zone.appendChild(chip);
  }
  return liste.length;
}

function rendreBarreExtensions(s) {
  const barre = document.getElementById("extbar");
  if (!barre) return;

  rendreEpingles(s);
  if (!s.barreExtensions) {
    barre.hidden = true;
    return;
  }
  barre.hidden = false;

  const zone = document.getElementById("ext-chips");
  // Une puce n'est reconstruite que si son nom, son etat ou sa couleur changent.
  const signature = (s.extensions || [])
    .map((e) => e.id + ":" + e.nom + ":" + (e.active ? 1 : 0) + ":" + (e.accent || ""))
    .join("|");
  if (signature === signaturePuces && zone.childElementCount > 0) {
    const nomMoteurInchange = document.getElementById("moteur-nom");
    if (nomMoteurInchange) nomMoteurInchange.textContent = (s.moteur && s.moteur.nom) || "—";
    return;
  }
  signaturePuces = signature;
  zone.textContent = "";
  const liste = s.extensions || [];
  if (!liste.length) {
    zone.appendChild(elem("span", "ext-chip off", "aucune extension"));
  }
  for (const e of liste) {
    const puce = elem("span", "pt");
    if (e.accent) puce.style.background = e.active ? e.accent : "";
    const chip = elem("button", "ext-chip" + (e.active ? "" : " off"));
    chip.appendChild(puce);
    chip.appendChild(elem("span", "nom", e.nom));
    chip.title = `${e.nom}${e.version ? " v" + e.version : ""}\n${e.description || ""}\n${(e.motifs || []).join("  ")}\n${e.active ? "Cliquer pour désactiver" : "Cliquer pour activer"}`;
    chip.addEventListener("pointerdown", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      ipc({ m: "extensionBasculer", id: e.id, actif: !e.active });
    });
    zone.appendChild(chip);
  }

  const nomMoteur = document.getElementById("moteur-nom");
  if (nomMoteur) nomMoteur.textContent = (s.moteur && s.moteur.nom) || "—";
  const chipMoteur = document.getElementById("btn-moteur");
  if (chipMoteur) chipMoteur.title = `Moteur de recherche : ${(s.moteur && s.moteur.nom) || "?"}\nCliquer pour ouvrir les réglages`;
}

/// Bouton « Téléchargements » de la barre : anneau de progression (ou rotation si la taille
/// est inconnue), nombre en cours, et un eclat quand un fichier vient d'arriver.
let dernierTermineVu = null;
function rendreTelechargements(t) {
  const b = document.getElementById("btn-dl");
  if (!b || !t) return;
  const actifs = t.actifs || 0;
  b.classList.toggle("actif", actifs > 0);
  b.classList.toggle("indetermine", actifs > 0 && (t.progression === null || t.progression === undefined));
  const anneau = document.getElementById("dl-avance");
  if (anneau) anneau.style.strokeDashoffset = String(97.4 * (1 - Math.min(1, Math.max(0, t.progression || 0))));
  const badge = document.getElementById("dl-badge");
  badge.hidden = actifs < 1;
  badge.textContent = actifs > 9 ? "9+" : String(actifs);
  const enCours = (t.liste || []).filter((d) => d.etat === "en_cours" || d.etat === "en_pause");
  b.title = actifs
    ? `Téléchargements : ${actifs} en cours${t.progression != null ? " — " + Math.round(t.progression * 100) + " %" : ""}\n${enCours.map((d) => d.fichier).slice(0, 3).join("\n")}`
    : "Téléchargements (Ctrl+J)";
  // Eclat : seulement pour un telechargement termine pendant que l'interface est ouverte.
  if (dernierTermineVu !== null && t.dernierTermine > dernierTermineVu) {
    b.classList.remove("arrive");
    void b.offsetWidth;
    b.classList.add("arrive");
    setTimeout(() => b.classList.remove("arrive"), 2000);
  }
  dernierTermineVu = t.dernierTermine || 0;
  // Point vert jusqu'a ce que la page des telechargements soit ouverte. Le dernier fichier vu
  // est garde d'un lancement a l'autre ; au tout premier lancement, rien n'est « non vu ».
  const recu = t.dernierTermine || 0;
  let vu = lireNombre(CLE_DL_VU);
  if (vu === null || pageInterneOuverte("telechargements")) {
    vu = recu;
    ecrireNombre(CLE_DL_VU, vu);
  }
  b.classList.toggle("nonvu", recu > vu);
}

const CLE_DL_VU = "trame.telechargements.vu";
function lireNombre(cle) {
  try {
    const v = localStorage.getItem(cle);
    return v === null ? null : Number(v) || 0;
  } catch {
    return 0;
  }
}
function ecrireNombre(cle, v) {
  try {
    localStorage.setItem(cle, String(v));
  } catch {}
}

/// La page affichee est-elle la page interne `nom` (reglages, telechargements) ?
function pageInterneOuverte(nom) {
  const u = (etat && etat.urlBrute) || "";
  return new RegExp("^(trame://localhost|https?://trame\\.localhost)/" + nom + "\\.html").test(u);
}

/// Allume le bouton de la barre dont le panneau ou la page est ouvert (maquettes 1 et 2).
function marquerBoutons() {
  const allumer = (id, oui) => {
    const b = document.getElementById(id);
    if (b) b.classList.toggle("ouvert", !!oui);
  };
  const panneau = document.getElementById("panneau");
  const montre = (id) => panneau && !panneau.hidden && !document.getElementById(id).hidden;
  allumer("btn-ext", montre("extensions"));
  allumer("btn-page", montre("menu-page"));
  allumer("btn-zap", etat && etat.zap && etat.zap.ouvert);
  allumer("btn-reglages", pageInterneOuverte("reglages"));
  allumer("btn-dl", pageInterneOuverte("telechargements"));
  allumer("btn-aide", pageInterneOuverte("aide") || montre("calque-raccourcis"));
  rendreVpn();
}

/**
 * La pastille VPN : elle dit, d'un coup d'oeil, si les pages passent par le tunnel.
 *   - tunnel monté  -> point vert, la bulle donne son nom ;
 *   - exigé, absent -> point rouge, la bulle dit que la navigation est bloquée ;
 *   - rien d'exigé  -> cachée.
 */
function rendreVpn() {
  const bouton = document.getElementById("btn-vpn");
  if (!bouton) return;
  const r = (etat && etat.reglages) || {};
  const tunnel = r.tunnel || null;
  const oblige = !!r.tunnelOblige;
  bouton.hidden = !tunnel && !oblige;
  bouton.classList.toggle("actif", !!tunnel);
  bouton.classList.toggle("bloque", !tunnel && oblige);
  bouton.title = tunnel
    ? `VPN actif : toutes les pages de Trame passent par « ${tunnel} »`
    : oblige
      ? "VPN absent : aucun tunnel monté, la navigation vers les sites est bloquée (Réglages → Confidentialité)"
      : "VPN";
}

function rendreBarre(s) {
  const c = champ();
  // On ne reecrit pas l'adresse pendant qu'on tape. Mais « le champ a le focus » ne suffit pas a
  // le dire : un clic dans la page (une autre webview) laisse le champ actif dans SON document,
  // et la barre affichait encore la page de connexion d'Amazon une fois connecte (constate le
  // 2026-11-21). Il faut donc aussi que la barre elle-meme ait le focus.
  const enSaisie = document.activeElement === c && document.hasFocus();
  if (!enSaisie) {
    c.value = s.interne ? "" : s.url;
    c.placeholder = s.actif
      ? "Chercher un onglet, un fil, une adresse — ou › pour les commandes"
      : "Saisir une adresse";
  }
  document.getElementById("btn-retour").disabled = !s.retourPossible;
  document.getElementById("btn-avant").disabled = !s.avantPossible;
  // Le puzzle ne porte un badge que pendant une installation : c'est la seule chose qui
  // merite d'attirer l'oeil sans qu'on l'ait demande.
  const badge = document.getElementById("ext-badge");
  const enCours = (s.installations || []).length;
  badge.hidden = !enCours;
  badge.textContent = enCours ? "…" : "";
  document.getElementById("btn-ext").classList.toggle("occupe", enCours > 0);

  rendreTelechargements(s.telechargements);
  rendreBarreExtensions(s);

  const carnet = s.carnet || {};
  const etoile = document.getElementById("btn-favori");
  etoile.hidden = !carnet.pageWeb;
  etoile.classList.toggle("on", !!carnet.favori);
  etoile.title =
    (carnet.favori ? "Modifier le favori : nom, dossier, supprimer (Ctrl+D)" : "Ajouter aux favoris (Ctrl+D)") +
    "\nClic droit : tous les favoris (Ctrl+Maj+O)";
  etoile.classList.toggle("volet-ouvert", !!s.voletFavoris);
  const badgePage = document.getElementById("page-badge");
  badgePage.hidden = !carnet.guetsNonVus;
  badgePage.textContent = carnet.guetsNonVus || "";

  if (!s.panneau && panneauOuvert) {
    panneauOuvert = false;
    document.getElementById("panneau").hidden = true;
  }
  if (extensionsVisibles) rendreExtensions(s);
  if (pageVisible) rendreMenuPage(s);
  marquerBoutons();
}

/* ---------------------------------------------------------- menu de la page */

let cibleMenu = null; // onglet clique dans le rail ; null : la page affichee (bouton « … »)
function ouvrirMenuPage(ancre) {
  ancreMenu = ancre && typeof ancre.y === "number" ? ancre : null;
  cibleMenu = ancre && ancre.cible ? ancre.cible : null;
  ouvrirPanneau();
  extensionsVisibles = false;
  commandesVisibles = false;
  pageVisible = true;
  document.getElementById("extensions").hidden = true;
  document.getElementById("resultats").hidden = true;
  document.getElementById("menu-commandes").hidden = true;
  document.getElementById("menu-page").hidden = false;
  signaturePage = "";
  if (etat) rendreMenuPage(etat);
}

/* ------------------------------------------------- menu des commandes (logo) */

/* Menu d'un acces du rail replie : la barre le dessine dans sa colonne de panneau, colle au rail
   (x = 6) et a la hauteur de l'icone — remonte s'il deborderait du bas de la fenetre. Il reprend
   la zone des commandes : un seul menu ouvert a la fois. */
let ancreAcces = null;
function ouvrirMenuAccesBarre(x) {
  ouvrirMenuCommandes(null);
  ancreAcces = { y: Number(x.y) || 0, h: Number(x.h) || 0 };
  const zone = document.getElementById("menu-commandes");
  zone.textContent = "";
  const m = menuAcces(x.acces, fermerPanneau);
  m.classList.add("dans-barre");
  zone.appendChild(m);
  const haut = zone.getBoundingClientRect().top;
  const hMenu = Math.ceil(m.getBoundingClientRect().height);
  const voulu = ancreAcces.y - haut;
  const maxi = ancreAcces.h ? ancreAcces.h - haut - 8 - hMenu : voulu;
  m.style.marginTop = Math.max(0, Math.min(voulu, maxi)) + "px";
  ajusterHauteur();
}

/* Fenetre d'un favori, sous l'etoile (Ctrl+D ou clic sur l'etoile) : la page est deja gardee
   quand elle s'ouvre. Nom et dossier se changent ici ; « Supprimer » retire le favori. Entree ou
   « Terminé » enregistre, cliquer ailleurs aussi (comme Chrome) ; Echap referme sans toucher au
   nom ni au dossier. Elle reprend la zone des commandes : un seul menu ouvert a la fois. */
let carteFavoriOuverte = null; // { url, enregistrer } tant que la fenetre est ouverte
function ouvrirCarteFavori(x) {
  ouvrirMenuCommandes(null);
  const zone = document.getElementById("menu-commandes");
  zone.textContent = "";
  const m = elem("div", "menu-acces-rail dans-barre carte-favori");
  const tete = elem("div", "mar-tete");
  tete.appendChild(elem("b", null, x.nouveau ? "Favori ajouté" : "Modifier le favori"));
  tete.appendChild(elem("span", null, x.url));
  m.appendChild(tete);
  const f = document.createElement("form");
  f.className = "mar-form";
  const champ = (libelle, valeur, indice) => {
    const l = elem("label", null, libelle);
    const i = document.createElement("input");
    i.type = "text";
    i.spellcheck = false;
    i.value = valeur || "";
    if (indice) i.placeholder = indice;
    l.appendChild(i);
    f.appendChild(l);
    return i;
  };
  const iNom = champ("Nom", x.titre);
  const iDossier = champ("Dossier", x.dossier, "Aucun, ou un nom (créé s'il n'existe pas)");
  const dossiers = x.dossiers || (etat && etat.carnet && etat.carnet.favorisDossiers) || [];
  if (dossiers.length) {
    const dl = document.createElement("datalist");
    dl.id = "liste-dossiers-favoris";
    for (const d of dossiers) {
      const o = document.createElement("option");
      o.value = d;
      dl.appendChild(o);
    }
    f.appendChild(dl);
    iDossier.setAttribute("list", dl.id);
  }
  const boutons = elem("div", "mar-boutons");
  const suppr = elem("button", "rouge gauche", "Supprimer");
  suppr.type = "button";
  suppr.title = "Retirer cette page des favoris";
  suppr.onclick = () => {
    carteFavoriOuverte = null;
    ipc({ m: "favoriRetirer", url: x.url });
    toast("Retiré des favoris.");
    fermerPanneau();
  };
  const ok = elem("button", "ok", "Terminé");
  ok.type = "submit";
  boutons.appendChild(suppr);
  boutons.appendChild(ok);
  f.appendChild(boutons);
  const enregistrer = () => {
    const titre = iNom.value.trim();
    const dossier = iDossier.value.trim();
    if (titre === (x.titre || "") && dossier === (x.dossier || "")) return;
    ipc({ m: "favoriEnregistrer", ancienne: x.url, url: x.url, titre, dossier });
  };
  carteFavoriOuverte = { url: x.url, enregistrer };
  f.onsubmit = (e) => {
    e.preventDefault();
    fermerPanneau();
  };
  f.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      carteFavoriOuverte = null;
      fermerPanneau();
    }
  });
  m.appendChild(f);
  zone.appendChild(m);
  // Collee sous l'etoile, bord droit aligne sur elle, sans sortir de la fenetre.
  const etoile = document.getElementById("btn-favori").getBoundingClientRect();
  const largeur = m.getBoundingClientRect().width || 290;
  const gauche = Math.max(6, Math.min(etoile.right - largeur, window.innerWidth - largeur - 6));
  m.style.marginLeft = Math.round(gauche) + "px";
  iNom.focus();
  iNom.select();
  ajusterHauteur();
}

/** Ctrl+/ : le calque des raccourcis, toute la largeur de la page, sous la barre. Échap ou un
 *  clic ailleurs le referme. Les lignes viennent de `notice.js` : la Notice et le calque ne
 *  peuvent pas se contredire, et `outils/tester-ui.mjs` verifie que chaque touche reelle y est. */
function ouvrirCalqueRaccourcis() {
  // Ouvert = vraiment a l'ecran : un drapeau seul pouvait survivre a une fermeture par l'hote.
  if (calqueVisible && panneauOuvert && !document.getElementById("calque-raccourcis").hidden) {
    fermerPanneau();
    return;
  }
  ancreAcces = null;
  ouvrirPanneau();
  extensionsVisibles = false;
  pageVisible = false;
  commandesVisibles = false;
  for (const id of ["extensions", "resultats", "menu-page", "menu-commandes"]) document.getElementById(id).hidden = true;
  const zone = document.getElementById("calque-raccourcis");
  zone.textContent = "";
  const tete = elem("div", "calque-tete");
  tete.appendChild(elem("b", "", "Raccourcis de Trame"));
  tete.appendChild(elem("span", "", "Échap pour fermer · F1 pour la notice complète"));
  zone.appendChild(tete);
  const groupes = new Map();
  for (const r of (window.NOTICE && window.NOTICE.raccourcis) || []) {
    if (!groupes.has(r.groupe)) groupes.set(r.groupe, []);
    groupes.get(r.groupe).push(r);
  }
  const cols = elem("div", "calque-colonnes");
  for (const [nom, lignes] of groupes) {
    const col = elem("div", "calque-colonne");
    col.appendChild(elem("div", "calque-groupe", nom));
    for (const r of lignes) {
      const l = elem("div", "calque-ligne");
      l.appendChild(elem("span", "", r.effet));
      l.appendChild(elem("kbd", "", r.touche));
      col.appendChild(l);
    }
    cols.appendChild(col);
  }
  zone.appendChild(cols);
  const pied = elem("button", "calque-notice", "Ouvrir la notice complète");
  pied.onclick = () => { ipc({ m: "raccourci", action: "aide" }); fermerPanneau(); };
  zone.appendChild(pied);
  zone.hidden = false;
  calqueVisible = true;
  calqueOuvertA = Date.now();
  ajusterHauteur();
}

// Appele par `raccourcis.js` sur Echap : le calque se ferme au lieu d'arreter la page.
// Dans le rail : Échap vide d'abord le filtre (le champ ne la reçoit jamais, raccourcis.js
// l'arrête à la capture), puis referme l'aperçu « Ranger par site ».
window.__trame_echap = () => {
  if (surface === "rail") {
    const champ = document.getElementById("filtre-rail-champ");
    if (champ && (filtreRail || document.activeElement === champ)) {
      viderFiltre(true);
      return true;
    }
    const apercu = document.getElementById("ranger-site");
    if (apercu && !apercu.hidden) {
      fermerRangerSite();
      return true;
    }
    return false;
  }
  if (!calqueVisible) return false;
  fermerPanneau();
  return true;
};

/* La fenetre change de taille, un menu ouvert : il se referme, comme les menus de Windows.
   Avant, il restait ouvert mais l'hote gardait la region decoupee a l'ANCIENNE place du menu,
   qui s'etait deplace avec son bouton : on voyait le fond du panneau, vide, et le bas du menu
   sortait de la fenetre (constat de Clement, 2026-11-24 ; `outils/eprouver-menus.mjs`).
   La taille de la FENETRE arrive par l'etat (`largeurFenetre`, `hauteurFenetre`) : celle de la
   barre ne dit rien, l'hote l'agrandit et l'elargit lui-meme pour dessiner ses menus. */
function tailleFenetreChangee() {
  if (surface === "rail") {
    fermerCommandesRail();
    fermerMenuAccesRail();
  } else if (panneauOuvert) {
    fermerPanneau();
  }
}
function ouvrirMenuCommandes(liste) {
  ancreAcces = null;
  ouvrirPanneau();
  extensionsVisibles = false;
  pageVisible = false;
  commandesVisibles = true;
  document.getElementById("extensions").hidden = true;
  document.getElementById("resultats").hidden = true;
  document.getElementById("menu-page").hidden = true;
  const zone = document.getElementById("menu-commandes");
  zone.hidden = false;
  zone.textContent = "";
  // Pas de classe « page » : sa hauteur maximale suit la fenetre de la barre, encore basse a
  // l'ouverture — le menu sortait tronque a une ligne (retour de Clement, 2026-11-22).
  if (liste) {
    const colonne = colonneCommandes(liste, fermerPanneau);
    zone.appendChild(colonne);
    // Bornee a la place reelle (fenetre, 720 px au plus pour la barre), et defilante : sans cela
    // ses 843 px sortaient de toute fenetre plus basse (`outils/eprouver-menus.mjs`, 2026-11-24).
    const plafond = Math.min(720, (etat && etat.hauteurFenetre) || 720);
    colonne.style.maxHeight = Math.max(160, plafond - zone.getBoundingClientRect().top - 8) + "px";
  }
  ajusterHauteur();
}

/** La colonne des commandes, commune au rail et a la barre. */
function colonneCommandes(liste, fermer) {
  const colonne = elem("div", "menu-colonne commandes");
  const tete = elem("div", "menu-tete");
  tete.appendChild(elem("span", "menu-titre", "Commandes"));
  colonne.appendChild(tete);
  for (const c of liste) {
    const ligne = elem("div", "menu-ligne");
    const b = elem("button", "menu-principal");
    b.title = c.titre;
    const corps = elem("span", "corps");
    corps.appendChild(elem("span", "n", c.titre));
    if (c.raccourci) corps.appendChild(elem("span", "d", c.raccourci));
    b.appendChild(corps);
    b.addEventListener("pointerdown", (ev) => {
      if (ev.button !== 0) return;
      ev.preventDefault();
      ev.stopPropagation();
      fermer();
      ipc({ m: "ouvrir", action: { type: "commande", id: c.id } });
    });
    ligne.appendChild(b);
    colonne.appendChild(ligne);
  }
  colonne.appendChild(elem("div", "menu-astuce", "Aussi au clavier : tapez « > » dans la barre d'adresse."));
  return colonne;
}

/* Rail deplie : le menu s'ouvre sous le logo, par-dessus les fils. */
function fermerCommandesRail() {
  const m = document.getElementById("commandes-rail");
  if (m) m.remove();
  document.removeEventListener("pointerdown", clicHorsCommandes, true);
  document.removeEventListener("keydown", echapCommandes, true);
  window.removeEventListener("blur", fermerCommandesRail);
}
function clicHorsCommandes(e) {
  const m = document.getElementById("commandes-rail");
  if (m && !m.contains(e.target)) fermerCommandesRail();
}
function echapCommandes(e) {
  if (e.key === "Escape") fermerCommandesRail();
}
function ouvrirCommandesRail(liste) {
  fermerCommandesRail();
  const m = elem("div", "commandes-rail");
  m.id = "commandes-rail";
  const tete = document.querySelector(".rail-tete");
  m.style.top = Math.round(tete ? tete.getBoundingClientRect().bottom + 4 : 56) + "px";
  m.appendChild(colonneCommandes(liste, fermerCommandesRail));
  document.getElementById("rail").appendChild(m);
  document.addEventListener("pointerdown", clicHorsCommandes, true);
  document.addEventListener("keydown", echapCommandes, true);
  window.addEventListener("blur", fermerCommandesRail);
}

/** Heure locale `h` dans `jours` jours, en ms (l'hote ne connait pas le fuseau). */
function aHeure(jours, h) {
  const d = new Date();
  d.setDate(d.getDate() + jours);
  d.setHours(h, 0, 0, 0);
  return d.getTime();
}

function echeances() {
  const now = Date.now();
  const d = new Date();
  const liste = [{ t: "Dans 1 h", quand: now + 3600e3, libelle: "dans 1 h" }];
  if (d.getHours() < 17) liste.push({ t: "Ce soir", quand: aHeure(0, 18), libelle: "ce soir à 18 h" });
  liste.push({ t: "Demain matin", quand: aHeure(1, 9), libelle: "demain à 9 h" });
  const versSamedi = (6 - d.getDay() + 7) % 7 || 7;
  if (versSamedi > 1) liste.push({ t: "Ce week-end", quand: aHeure(versSamedi, 10), libelle: "samedi à 10 h" });
  const versLundi = (8 - d.getDay()) % 7 || 7;
  liste.push({ t: "Lundi", quand: aHeure(versLundi, 9), libelle: "lundi à 9 h" });
  return liste;
}

function lignePage(nom, detail, ic, message, classe) {
  const ligne = elem("div", "menu-ligne" + (classe ? " " + classe : ""));
  const f = document.createDocumentFragment();
  const boite = elem("span", "menu-icone page");
  boite.appendChild(icone(ic, "petit"));
  f.appendChild(boite);
  const corps = elem("span", "corps");
  corps.appendChild(elem("span", "n", nom));
  if (detail) corps.appendChild(elem("span", "d", detail));
  f.appendChild(corps);
  const b = actionMenu("menu-principal", nom, message, f);
  ligne.appendChild(b);
  return ligne;
}

/** « Copier l'adresse » : le presse-papiers est celui de la barre (ce document), pas l'hote. */
function ligneCopierAdresse(url) {
  const ligne = elem("div", "menu-ligne");
  const b = elem("button", "menu-principal");
  b.title = url;
  const boite = elem("span", "menu-icone page");
  boite.appendChild(icone("external", "petit"));
  b.appendChild(boite);
  const corps = elem("span", "corps");
  corps.appendChild(elem("span", "n", "Copier l'adresse"));
  corps.appendChild(elem("span", "d", url.length > 60 ? url.slice(0, 57) + "…" : url));
  b.appendChild(corps);
  b.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    const fini = () => {
      fermerPanneau();
      toast("Adresse copiée.");
    };
    const secours = () => {
      const t = document.createElement("textarea");
      t.value = url;
      document.body.appendChild(t);
      t.select();
      try { document.execCommand("copy"); } catch (e) {}
      t.remove();
      fini();
    };
    if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(url).then(fini, secours);
    else secours();
  });
  ligne.appendChild(b);
  return ligne;
}

/** « Copier le titre » : meme presse-papiers que l'adresse, mais le texte de l'onglet. */
function ligneCopierTitre(titre, url) {
  const ligne = elem("div", "menu-ligne");
  const b = elem("button", "menu-principal");
  b.title = titre;
  const boite = elem("span", "menu-icone page");
  boite.appendChild(icone("livre", "petit"));
  b.appendChild(boite);
  const corps = elem("span", "corps");
  corps.appendChild(elem("span", "n", "Copier le titre"));
  corps.appendChild(elem("span", "d", titre.length > 60 ? titre.slice(0, 57) + "…" : titre));
  b.appendChild(corps);
  b.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    const fini = () => {
      fermerPanneau();
      toast("Titre copié.");
    };
    const secours = () => {
      const t = document.createElement("textarea");
      t.value = titre;
      document.body.appendChild(t);
      t.select();
      try { document.execCommand("copy"); } catch (e) {}
      t.remove();
      fini();
    };
    if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(titre).then(fini, secours);
    else secours();
  });
  ligne.appendChild(b);
  return ligne;
}

function puces(liste) {  const zone = elem("div", "menu-puces");
  for (const p of liste) {
    const b = actionMenu("puce" + (p.classe ? " " + p.classe : ""), p.titre || p.t, p.message);
    b.textContent = p.t;
    zone.appendChild(b);
  }
  return zone;
}

function rendreMenuPage(s) {
  const zone = document.getElementById("menu-page");
  const c = s.carnet || {};
  const onglets = s.onglets || [];
  const affiche = onglets.find((o) => o.actif) || {};
  // L'onglet vise : celui du clic droit dans le rail, sinon la page affichee. Les lignes propres
  // a la page (favori, imprimer, guetter, cote a cote…) ne valent que pour la page affichee.
  const actif = (cibleMenu && onglets.find((o) => o.id === cibleMenu)) || affiche;
  const surPage = actif.id === affiche.id;
  const fils = (s.fils || []).map((f) => [f.id, f.nom]);
  // Utile des deux cotes du menu (page affichee ou onglet du rail) : le cote a cote nomme ses
  // pages par leur titre.
  const titreCourt = (o, max) => {
    const t = (o && (o.titre || o.urlCourte)) || "cette page";
    const n = max || 32;
    return t.length > n ? t.slice(0, n - 1) + "…" : t;
  };
  const parId = (id) => onglets.find((o) => o.id === id) || {};
  const signature = JSON.stringify([c, actif.id, actif.fermeture, actif.titre, actif.eveille, actif.muet, actif.fil, fils, s.url, surPage, actif.ancre, actif.alire]);
  if (signature === signaturePage && zone.childElementCount) return;
  signaturePage = signature;
  zone.textContent = "";
  const colonne = elem("div", "menu-colonne page");
  zone.appendChild(colonne);

  const tete = elem("div", "menu-tete");
  tete.appendChild(elem("span", "menu-titre", surPage ? "Cette page" : "Cet onglet — " + (actif.titre || actif.urlCourte || "")));
  colonne.appendChild(tete);

  // L'onglet lui-meme : tout ce qu'on peut lui faire, pas seulement la veille et le son.
  if (actif.id) {
    // Fermer : l'action la plus attendue d'un menu d'onglet, et elle manquait.
    colonne.appendChild(lignePage("Fermer l'onglet", surPage ? "Ctrl+W" : "sans l'afficher", "x", { m: "fermer", id: actif.id }));
    const dansLeFil = onglets.filter((o) => o.fil === actif.fil && o.id !== actif.id).length;
    if (dansLeFil > 0) {
      colonne.appendChild(
        lignePage(
          "Fermer les autres du fil",
          `${dansLeFil} autre(s) · Ctrl+Maj+T les rouvre`,
          "x",
          { m: "fermerAutres", id: actif.id }
        )
      );
    }
    colonne.appendChild(lignePage("Dupliquer l'onglet", "même fil, juste à côté", "plus", { m: "dupliquer", id: actif.id }));
    colonne.appendChild(
      actif.eveille
        ? lignePage("Mettre en veille", surPage ? "libère sa mémoire ; on passe à l'onglet précédent" : "libère sa mémoire, rien n'est fermé", "sleep", { m: "endormir", id: actif.id })
        : lignePage("Réveiller", "recharge la page en arrière-plan, sans l'afficher", "reload", { m: "reveillerFond", id: actif.id })
    );
    colonne.appendChild(lignePage("Recharger", surPage ? "F5" : "", "reload", { m: "recharger", id: actif.id }));
    colonne.appendChild(
      actif.muet
        ? lignePage("Remettre le son", "", "son", { m: "muet", id: actif.id }, "on")
        : lignePage("Couper le son", "cet onglet seulement", "muet", { m: "muet", id: actif.id })
    );
    colonne.appendChild(
      actif.epingle
        ? lignePage("Désépingler", "l'onglet retourne dans son fil", "pin", { m: "epingler", id: actif.id, actif: false }, "on")
        : lignePage("Épingler", "une tuile en haut du rail, toujours ouverte, jamais fermée par erreur", "pin", { m: "epingler", id: actif.id, actif: true })
    );
    // L'ancre n'a plus de sens sur un épinglé : il ne s'endort déjà jamais.
    if (!actif.epingle) {
      colonne.appendChild(
        actif.ancre
          ? lignePage("Détacher", "l'onglet redevient sensible à la veille", "cible", { m: "ancrer", id: actif.id, actif: false }, "on")
          : lignePage("Ancrer", "cet onglet ne refroidit jamais, il reste éveillé", "cible", { m: "ancrer", id: actif.id, actif: true })
      );
    }
    colonne.appendChild(
      actif.alire
        ? lignePage("Retirer de « à lire »", "", "livre", { m: "alire", id: actif.id, actif: false }, "on")
        : lignePage("À lire plus tard", "le garde hors de la veille, pour y revenir", "livre", { m: "alire", id: actif.id, actif: true })
    );
    if (actif.url && /^https?:/.test(actif.url)) {
      // Un site, pas une page : c'est ce que la bande du rail et le Nouvel onglet attendent.
      colonne.appendChild(
        lignePage("Ajouter aux accès rapides", "le site, pas cette page", "points", { m: "accesDepuisOnglet", onglet: actif.id })
      );
    }
    if (actif.url && /^(https?|file):/.test(actif.url)) colonne.appendChild(ligneCopierAdresse(actif.url));
    if (actif.titre) colonne.appendChild(ligneCopierTitre(actif.titre, actif.url));
    const autres = (s.fils || []).filter((f) => f.id !== actif.fil);
    colonne.appendChild(elem("div", "menu-sous", "Déplacer vers un fil"));
    colonne.appendChild(
      puces(
        autres
          .map((f) => ({ t: f.nom, titre: "Ranger cet onglet dans « " + f.nom + " »", message: { m: "tisser", onglet: actif.id, fil: f.id } }))
          .concat([{ t: "＋ Nouveau fil", titre: "Ouvrir un nouveau fil avec cet onglet", message: { m: "tisser", onglet: actif.id, fil: 0 } }])
      )
    );
  }

  if (c.pageWeb && surPage) {
    colonne.appendChild(
      lignePage(c.favori ? "Modifier le favori" : "Ajouter aux favoris", "Ctrl+D", "etoile", { m: "favori" }, c.favori ? "on" : "")
    );
    colonne.appendChild(lignePage("Imprimer ou enregistrer en PDF", "Ctrl+P", "imprimer", { m: "imprimer" }));
    colonne.appendChild(lignePage("Chercher dans la page", "Ctrl+F", "search", { m: "chercherPage" }));
    // La navigation privee se trouve la ou l'on cherche une action sur la page en cours.
    colonne.appendChild(
      lignePage(
        "Ouvrir en navigation privée",
        "Ctrl+Maj+N · rien n'est gardé, ni onglets, ni historique, ni cookies",
        "masque",
        { m: "prive" }
      )
    );
    if (actif.url && /^https?:/.test(actif.url)) {
      let hote = "";
      try {
        hote = new URL(actif.url).hostname.replace(/^www\./, "");
      } catch (_) {}
      colonne.appendChild(
        lignePage(
          "Effacer les cookies de ce site",
          (hote ? hote + " · " : "") + "vous déconnecte de ce site, qui redemandera votre choix de cookies",
          "x",
          { m: "effacerCookiesSite", onglet: actif.id }
        )
      );
    }
  }

  // Rendez-vous
  colonne.appendChild(elem("div", "menu-section", "Rendez-vous — l'onglet dort hors du rail et revient seul"));
  colonne.appendChild(
    puces(echeances().map((e) => ({ t: e.t, titre: "Revient " + e.libelle, message: { m: "rendezVous", id: actif.id, quand: e.quand, libelle: e.libelle } })))
  );
  const fermetures = [
    { t: "Dans 1 h", quand: Date.now() + 3600e3, libelle: "dans 1 h" },
    { t: "Dans 3 h", quand: Date.now() + 3 * 3600e3, libelle: "dans 3 h" },
    { t: "Ce soir", quand: aHeure(new Date().getHours() >= 23 ? 1 : 0, 23), libelle: "ce soir à 23 h" },
  ].map((e) => ({ t: e.t, titre: "Se ferme " + e.libelle, message: { m: "fermeture", id: actif.id, quand: e.quand, libelle: e.libelle } }));
  if (actif.fermeture) {
    fermetures.push({ t: "Annuler (" + heure(actif.fermeture) + ")", classe: "annuler", message: { m: "fermeture", id: actif.id, quand: null } });
  }
  colonne.appendChild(elem("div", "menu-sous", "Fermer tout seul"));
  colonne.appendChild(puces(fermetures));

  if (!surPage) {
    // Un onglet qui n'est pas a l'ecran, pendant un cote a cote : il peut prendre L'UNE DES DEUX
    // places. C'est le seul endroit d'ou l'on remplace la page de gauche — l'ancienne regle ne
    // savait que remplacer la droite (mesure du 2026-11-26).
    const paire = c.cote && c.cote.affiche ? c.cote : null;
    if (paire && actif.id && actif.id !== paire.gauche && actif.id !== paire.droite) {
      colonne.appendChild(elem("div", "menu-section", "Côte à côte"));
      colonne.appendChild(
        lignePage("Remplacer la page de gauche", `« ${titreCourt(parId(paire.gauche))} » laisse sa place`, "cote", {
          m: "coteAvec",
          id: actif.id,
          cote: "gauche",
        })
      );
      colonne.appendChild(
        lignePage("Remplacer la page de droite", `« ${titreCourt(parId(paire.droite))} » laisse sa place · Maj+clic fait pareil`, "cote", {
          m: "coteAvec",
          id: actif.id,
          cote: "droite",
        })
      );
    }
    colonne.appendChild(elem("div", "menu-astuce", "Clic sur l'onglet pour l'afficher : favori, impression, guet et côte à côte s'y trouvent."));
    placerMenuPage();
    ajusterHauteur();
    return;
  }

  // Cote a cote : OU arrive la page. Mesure du 2026-11-26 (sonde sur le vrai binaire) : la page
  // neuve prenait toujours la droite, et la page de gauche n'etait jamais remplacee — elle etait
  // « la page ou j'etais », pas un endroit. Desormais la page neuve prend la place de celle qu'on
  // NE LIT PAS, et le menu dit les deux cotes a la main : c'est la fenetre de destination.
  colonne.appendChild(elem("div", "menu-section", "Côte à côte"));
  const paire = c.cote && c.cote.affiche ? c.cote : null;
  if (paire) {
    colonne.appendChild(
      puces([
        { t: "Inverser", message: { m: "coteInverser" } },
        { t: c.cote.lie ? "Défilement lié ✓" : "Lier le défilement", classe: c.cote.lie ? "on" : "", message: { m: "coteLie", actif: !c.cote.lie } },
        { t: "Quitter", classe: "annuler", message: { m: "coteFermer" } },
      ])
    );
    colonne.appendChild(elem("div", "menu-astuce", "Faites glisser la séparation entre les deux pages pour changer leur largeur."));
    colonne.appendChild(
      elem("div", "menu-astuce", "Pour changer une des deux pages : clic droit sur un onglet du rail → « Remplacer la page de gauche » (ou de droite).")
    );
  } else {
    // Aucune paire affichee : la page a placer est l'onglet du clic droit, sinon celle qu'on a
    // regardee juste avant. Elle prend le cote demande, l'onglet affiche garde l'autre.
    const aPlacer = cibleMenu ? actif : c.precedent;
    if (aPlacer && aPlacer.id && affiche.id && aPlacer.id !== affiche.id) {
      colonne.appendChild(
        lignePage("À gauche", `« ${titreCourt(aPlacer)} » à gauche, « ${titreCourt(affiche)} » à droite`, "cote", {
          m: "coteAvec",
          id: aPlacer.id,
          cote: "gauche",
        })
      );
      colonne.appendChild(
        lignePage("À droite", `« ${titreCourt(aPlacer)} » à droite, « ${titreCourt(affiche)} » à gauche · Maj+clic fait pareil`, "cote", {
          m: "coteAvec",
          id: aPlacer.id,
          cote: "droite",
        })
      );
    }
  }
  colonne.appendChild(
    elem("div", "menu-astuce", "Dans la barre d'adresse : Alt+Entrée ouvre dans un nouvel onglet de ce fil, Maj+Entrée à côté de cette page.")
  );

  // Guets
  colonne.appendChild(elem("div", "menu-section", "Guetteur — prévient quand un élément change"));
  if (c.pageWeb) {
    colonne.appendChild(lignePage("Guetter un élément de cette page", "un prix, un stock, un résultat…", "cible", { m: "guetPoser" }));
  }
  for (const g of c.guets || []) {
    const ligne = elem("div", "menu-ligne guet" + (g.vu ? "" : " change"));
    const f = document.createDocumentFragment();
    const corps = elem("span", "corps");
    corps.appendChild(elem("span", "n", g.libelle));
    let detail = g.texte;
    if (!g.vu && g.ancien) detail = g.ancien + " → " + g.texte;
    else if (g.enCours) detail = "relecture en cours… · " + g.texte;
    else if (g.echecs) detail = "élément introuvable (" + g.echecs + ") · dernier : " + g.texte;
    corps.appendChild(elem("span", "d", detail));
    f.appendChild(corps);
    const b = actionMenu("menu-principal", "Ouvrir la page guettée", { m: "guetOuvrir", id: g.id }, f);
    ligne.appendChild(b);
    const relire = actionMenu("menu-epingle", "Relire maintenant", { m: "guetRelire", id: g.id }, icone("reload", "petit"));
    ligne.appendChild(relire);
    const retirer = actionMenu("menu-epingle", "Ne plus guetter", { m: "guetRetirer", id: g.id }, icone("x", "petit"));
    ligne.appendChild(retirer);
    colonne.appendChild(ligne);
  }

  // Memoire de lecture
  colonne.appendChild(elem("div", "menu-section", "Mémoire de lecture"));
  if (!(s.reglages && s.reglages.memoireLecture)) {
    colonne.appendChild(lignePage("Activer la mémoire de lecture", "retrouver une page par une phrase lue", "livre", { m: "memoireLecture", actif: true }));
  } else {
    colonne.appendChild(elem("div", "menu-astuce", "Tapez ? suivi de quelques mots dans la barre pour retrouver une page lue. Tout reste sur ce PC."));
    if (c.pageWeb && !c.lectureExclu) {
      colonne.appendChild(lignePage("Ne jamais garder ce site", "et effacer ce qui en a été gardé", "livre", { m: "lectureExclure" }));
    } else if (c.lectureExclu) {
      colonne.appendChild(elem("div", "menu-astuce", "Ce site n'est jamais gardé (Réglages pour changer)."));
    }
  }
  colonne.appendChild(elem("div", "menu-section", "Aide"));
  colonne.appendChild(lignePage("Notice de Trame", "F1 · tous les raccourcis : Ctrl+/", "aide", { m: "raccourci", action: "aide" }));
  colonne.appendChild(lignePage("Nouveautés", "ce qui a changé, version par version", "etoile", { m: "raccourci", action: "nouveautes" }));
  placerMenuPage();
  ajusterHauteur();
}

/**
 * Menu ouvert par un clic droit sur un onglet du rail : colle au rail, a la hauteur du clic
 * (remonte s'il deborderait du bas de la fenetre). Ouvert par le bouton « … » : sous ce bouton,
 * a droite, comme avant.
 */
function placerMenuPage() {
  const zone = document.getElementById("menu-page");
  const colonne = zone.querySelector(".menu-colonne");
  if (!colonne) return;
  colonne.classList.toggle("ancre", !!ancreMenu);
  poserPoignee(colonne);
  const haut = zone.getBoundingClientRect().top;
  const marge = 8;
  // Hauteur choisie a la poignee (gardee d'une ouverture a l'autre), bornee par la place reelle.
  const choisie = tailleMenuChoisie();
  if (!ancreMenu) {
    // Sous le bouton « … » : l'hote accorde 720 px au plus a la barre, et jamais plus que la
    // fenetre. La hauteur maximale ne suit pas 100vh : la barre, encore basse a l'ouverture,
    // bridait le menu a quelques lignes. Mais supposer 720 px coupait le bas du menu (son
    // « Côte à côte → Quitter ») dans une fenetre plus basse, sans defilement possible (2026-11-24).
    const plafond = Math.min(720, (etat && etat.hauteurFenetre) || 720);
    const dispoBouton = Math.max(160, plafond - haut - marge);
    colonne.style.marginTop = "";
    colonne.style.maxHeight = Math.min(dispoBouton, choisie || dispoBouton) + "px";
    return;
  }
  const dispo = Math.max(160, ancreMenu.h - haut - 2 * marge);
  colonne.style.maxHeight = Math.min(dispo, choisie || dispo) + "px";
  colonne.style.marginTop = "0px";
  const hMenu = Math.ceil(colonne.getBoundingClientRect().height);
  const voulu = ancreMenu.y - haut - 12;
  const maxi = ancreMenu.h - haut - marge - hMenu;
  colonne.style.marginTop = Math.max(0, Math.min(voulu, maxi)) + "px";
}

/* Taille du menu de la page, choisie a la poignee du bas (gardee dans ce profil seulement).
   Version 2 de la cle : les hauteurs enregistrees avant la 0.4.57 sont IGNOREES. Constat du
   2026-11-23 chez Clement — un menu plafonne a 250 px alors qu'il lui en fallait 893, coupe nette,
   parce qu'une valeur avait ete enregistree par un simple clic sur la poignee (voir `poserPoignee`)
   et qu'aucun moyen visible ne permettait de revenir en arriere. */
const CLE_TAILLE_MENU = "trame.menuPage.hauteur.v2";
function tailleMenuChoisie() {
  try {
    const v = parseInt(localStorage.getItem(CLE_TAILLE_MENU) || "", 10);
    return v >= 160 ? v : 0;
  } catch (e) {
    return 0;
  }
}
function poserPoignee(colonne) {
  if (colonne.querySelector(".menu-poignee")) return;
  const p = elem("div", "menu-poignee");
  p.title = "Glisser pour agrandir ou réduire le menu · double-clic : taille automatique";
  p.appendChild(elem("span", "trait"));
  p.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    p.setPointerCapture(e.pointerId);
    const depart = e.clientY;
    const hDepart = colonne.getBoundingClientRect().height;
    // Un CLIC sur la poignee ne doit rien enregistrer : seule une vraie traction choisit une
    // hauteur. Sans cela, un clic (ou un clic droit a cote) memorisait la hauteur du moment —
    // et un menu plus tardif restait plafonne a cette valeur, coupe au milieu de ses lignes
    // (constat du 2026-11-23 : 250 px enregistres pour un contenu de 893).
    let tiree = false;
    // Place reelle : jusqu'au bas de la fenetre (ancre) ou jusqu'aux 720 px de la barre.
    const haut = colonne.getBoundingClientRect().top;
    const limite = Math.max(160, (ancreMenu ? ancreMenu.h : 720) - haut - 8);
    const bouger = (ev) => {
      if (!tiree && Math.abs(ev.clientY - depart) < 4) return;
      tiree = true;
      const h = Math.round(Math.min(limite, Math.max(160, hDepart + ev.clientY - depart)));
      colonne.style.maxHeight = h + "px";
      colonne.style.height = h + "px";
      ajusterHauteur();
    };
    const lacher = () => {
      p.removeEventListener("pointermove", bouger);
      p.removeEventListener("pointerup", lacher);
      p.removeEventListener("pointercancel", lacher);
      const h = Math.round(colonne.getBoundingClientRect().height);
      colonne.style.height = "";
      if (tiree) {
        try {
          localStorage.setItem(CLE_TAILLE_MENU, String(h));
        } catch (err) {
          /* stockage indisponible : la taille vaut pour cette ouverture */
        }
      }
      placerMenuPage();
      ajusterHauteur();
    };
    p.addEventListener("pointermove", bouger);
    p.addEventListener("pointerup", lacher);
    p.addEventListener("pointercancel", lacher);
  });
  p.addEventListener("dblclick", (e) => {
    e.preventDefault();
    try {
      localStorage.removeItem(CLE_TAILLE_MENU);
    } catch (err) {
      /* rien a oublier */
    }
    placerMenuPage();
    ajusterHauteur();
  });
  colonne.appendChild(p);
}

/** Alt : nouvel onglet dans le fil courant. Maj : a cote de la page affichee. */
function mode(e) {
  if (!e) return "";
  return e.altKey ? "onglet" : e.shiftKey ? "cote" : "";
}

function ouvrir(item, m) {
  ipc(m ? { m: "ouvrir", action: item.action, mode: m } : { m: "ouvrir", action: item.action });
  fermerPanneau();
}

function bouger(pas) {
  if (!items.length) return;
  selection = (selection + pas + items.length) % items.length;
  surligner();
  const actif = document.querySelector(".resultat.sur");
  if (actif) actif.scrollIntoView({ block: "nearest" });
}

function valider(e) {
  const m = mode(e);
  if (selection >= 0 && items[selection]) {
    ouvrir(items[selection], m);
    return;
  }
  const valeur = champ().value.trim();
  if (valeur) ipc(m ? { m: "naviguer", url: valeur, mode: m } : { m: "naviguer", url: valeur });
  fermerPanneau();
}

/* ------------------------------------------------------------------ commun */

function brancherBarre() {
  const c = champ();
  let minuterie = null;
  c.addEventListener("input", () => {
    clearTimeout(minuterie);
    minuterie = setTimeout(() => {
      ouvrirPanneau();
      demander();
    }, 90);
  });
  c.addEventListener("focus", () => {
    ouvrirPanneau();
    demander();
  });
  c.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      valider(e);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      bouger(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      bouger(-1);
    } else if (e.key === "Escape") {
      e.preventDefault();
      fermerPanneau();
    }
  });

  document.getElementById("btn-retour").onclick = () => ipc({ m: "retour" });
  document.getElementById("btn-avant").onclick = () => ipc({ m: "avant" });
  document.getElementById("btn-recharger").onclick = () => ipc({ m: "recharger" });
  document.getElementById("btn-ext").onclick = () => {
    if (extensionsVisibles) {
      fermerPanneau();
      return;
    }
    ouvrirPanneau();
    signatureMenu = "";
    if (etat) rendreExtensions(etat);
  };
  document.getElementById("btn-reglages").onclick = () => ipc({ m: "ouvrirReglages" });
  // Clic droit sur l'étoile : le volet de tous les favoris (variante 2B, 2026-12-12).
  document.getElementById("btn-favori").oncontextmenu = (e) => {
    e.preventDefault();
    fermerPanneau();
    ipc({ m: "voletFavoris" });
  };
  document.getElementById("btn-favori").onclick = (e) => {
    e.stopPropagation();
    // Second clic sur l'etoile, fenetre ouverte : elle se referme (en gardant ce qui est tape).
    if (carteFavoriOuverte) {
      fermerPanneau();
      return;
    }
    ipc({ m: "favori" });
  };
  document.getElementById("btn-page").onclick = () => {
    if (pageVisible) {
      fermerPanneau();
      return;
    }
    ouvrirMenuPage();
  };
  // Raccourcis de la barre elle-meme (le focus y est quand on tape une adresse).
  document.addEventListener("keydown", (e) => {
    const ctrl = e.ctrlKey || e.metaKey;
    const k = (e.key || "").toLowerCase();
    if (ctrl && k === "d") {
      e.preventDefault();
      ipc({ m: "favori" });
    } else if (ctrl && k === "p") {
      e.preventDefault();
      ipc({ m: "imprimer" });
    }
  });
  document.getElementById("btn-zap").onclick = () => ipc({ m: "zap" });
  document.getElementById("btn-aide").onclick = () => ipc({ m: "raccourci", action: "aide" });
  // La pastille VPN mène aux réglages du tunnel : c'est là qu'on l'allume, qu'on l'éteint ou
  // qu'on importe une configuration.
  document.getElementById("btn-vpn").onclick = () => ipc({ m: "ouvrirReglages", rubrique: "confidentialite" });
  document.getElementById("btn-dl").onclick = () => ipc({ m: "ouvrirTelechargements" });
  // Le panneau s'ouvre et se ferme a plusieurs endroits : on suit ses `hidden` pour allumer
  // le bon bouton, plutot que d'appeler marquerBoutons() partout.
  const panneau = document.getElementById("panneau");
  if (panneau) new MutationObserver(marquerBoutons).observe(panneau, { attributes: true, attributeFilter: ["hidden"], subtree: true });
  document.getElementById("btn-moteur").onclick = () => ipc({ m: "ouvrirReglages" });
  document.getElementById("btn-dossier-ext").onclick = () => ipc({ m: "dossierExtensions" });

  // Perdre le focus de la fenetre = clic dans la page : le panneau se referme.
  window.addEventListener("blur", () => {
    // Le calque vient de s'ouvrir sur Ctrl+/ : l'hote donne alors le focus a la barre, et ce
    // passage produit un « blur » qui le refermait aussitot (mesure du 2026-11-24, banc des menus).
    if (calqueVisible && Date.now() - calqueOuvertA < 400) return;
    if (panneauOuvert) fermerPanneau();
    // La saisie est abandonnee : le champ reprend l'adresse reelle de la page tout de suite,
    // sans attendre la prochaine poussee d'etat.
    const c = champ();
    if (document.activeElement === c) {
      c.blur();
      if (etat) c.value = etat.interne ? "" : etat.url;
    }
  });
}

function brancherRail() {
  // Toute action dans le rail ferme le panneau de la barre (un clic dans la page ou le rail
  // ne retire pas le focus de la barre : deux webviews voisines, pas de `blur`).
  let dernierClic = 0;
  document.addEventListener(
    "pointerdown",
    () => {
      const maintenant = Date.now();
      if (maintenant - dernierClic < 300) return;
      dernierClic = maintenant;
      ipc({ m: "clicPage" });
    },
    true
  );

  document.getElementById("btn-nouvel").onclick = () => ipc({ m: "nouvelOnglet" });
  brancherFiltre();
  document.getElementById("btn-ranger-site").onclick = ouvrirRangerSite;
  document.getElementById("btn-recents").onclick = basculerRecents;
  // Clic droit sur le logo : la liste des commandes (elle ne s'affiche plus sous la barre vide).
  const marque = document.querySelector(".rail-tete .marque");
  if (marque) {
    marque.oncontextmenu = (e) => {
      e.preventDefault();
      // Rail replie (64 px) : trop etroit, la barre dessine le menu.
      ipc({ m: "menuCommandes", ici: window.innerWidth >= 180 });
    };
  }
  // Replier ou deplier le rail, a toute largeur de fenetre (choix retenu dans la session).
  const btnRail = document.getElementById("btn-rail");
  if (btnRail) btnRail.onclick = () => ipc({ m: "rail" });
  document.getElementById("btn-trame-vue").onclick = () => ipc({ m: "trame" });
  document.getElementById("btn-veille").onclick = () => ipc({ m: "endormirFroids" });
  // Navigation privee, depuis le pied du rail : meme message que Ctrl+Maj+N, qui reste le
  // raccourci pour qui le connait. L'entree existe pour qui ne le connait pas.
  document.getElementById("btn-prive").onclick = () => ipc({ m: "prive" });
  document.getElementById("btn-capsules").onclick = () => basculerVolet("capsules");
  // La revue : les onglets laisses de cote depuis trois jours, a garder ou a fermer d'un clic.
  const btnRevue = document.getElementById("btn-revue");
  if (btnRevue) btnRevue.onclick = () => basculerVolet("revue");
  document.getElementById("volet-fermer").onclick = () => {
    document.getElementById("volet").hidden = true;
  };

  // Deposer un onglet sur la bande d'acces rapides : il devient un acces rapide du rail.
  const bande = document.getElementById("bande-acces");
  bande.addEventListener("dragover", (e) => {
    if (glisseRail) return;
    e.preventDefault();
    bande.classList.add("survol-tissage");
  });
  bande.addEventListener("dragleave", () => bande.classList.remove("survol-tissage"));
  bande.addEventListener("drop", (e) => {
    e.preventDefault();
    bande.classList.remove("survol-tissage");
    if (glisseRail) return;
    const id = Number(e.dataTransfer.getData("text/plain"));
    if (id) ipc({ m: "accesDepuisOnglet", onglet: id, rail: true });
  });

  const depot = document.getElementById("depot");
  depot.hidden = false;
  depot.addEventListener("dragover", (e) => {
    e.preventDefault();
    depot.classList.add("survol-tissage");
  });
  depot.addEventListener("dragleave", () => depot.classList.remove("survol-tissage"));
  depot.addEventListener("drop", (e) => {
    e.preventDefault();
    depot.classList.remove("survol-tissage");
    const id = Number(e.dataTransfer.getData("text/plain"));
    if (id) {
      // Le fil neuf arrive en bas d'un rail souvent long : le rail ira le montrer.
      ongletAMontrer = id;
      ipc({ m: "tisser", onglet: id, fil: 0 });
    }
  });
  // Ranger les groupes du rail : le pointeur est suivi sur le document, parce que la carte
  // saisie ne recoit plus les evenements des qu'on la fait glisser hors de sa tete.
  document.addEventListener("pointermove", suivreRangement);
  document.addEventListener("pointerup", relacherRangement);
  // Un geste interrompu par le systeme (perte de capture, fenetre inactive) n'est pas un depot :
  // on range a la hauteur 0, ce qui mettrait le groupe en tete sans l'avoir demande.
  document.addEventListener("pointercancel", annulerRangement);
  window.addEventListener("blur", annulerRangement);
}

/* ------------------------------------------------------------------ depart */

if (surface === "rail") {
  document.getElementById("rail").hidden = false;
  brancherRail();
  // Rail replie (64 px) : une bulle dessinee ici serait coupee par le bord de la webview. C'est
  // la barre qui la dessine, en carte juste a droite de l'icone (l'hote relaie `bulle`).
  TrameBulles.brancher({
    deleguer: {
      actif: () => window.innerWidth < 130,
      montrer: (r, texte) => ipc({ m: "bulle", texte, y: Math.round(r.top) }),
      cacher: () => ipc({ m: "bulle" }),
    },
  });
} else {
  document.getElementById("barre").hidden = false;
  brancherBarre();
  // La barre ne fait que 45 a 85 px de haut : une bulle qui n'y tient pas (puces d'extensions,
  // barre sans rangee d'extensions) passe par la colonne du panneau — l'hote agrandit la barre
  // et ne decoupe que cette carte, la page reste visible et cliquable autour (`superposer`).
  TrameBulles.brancher({
    hote: {
      montrer(zone, hauteur) {
        if (panneauOuvert) return 0; // un vrai menu occupe deja la colonne
        // L'hote borne la hauteur a 150 px au moins : la carte va jusqu'en bas de cette bande.
        const bas = Math.max(150, zone.y + hauteur);
        ipc({ m: "panneau", open: true, zone, hauteur: bas });
        return bas;
      },
      cacher() {
        if (!panneauOuvert) ipc({ m: "panneau", open: false });
      },
    },
  });
}
initFenetre();

  // Handshake : le premier message peut se perdre si la page s'annonce trop tot.
  let essais = 0;
  const annonce = () => {
    if (pret) return;
    essais += 1;
    ipc({ m: "pret", surface });
    if (essais > 20) clearInterval(minuteriePret);
  };
  const minuteriePret = setInterval(annonce, 700);
  annonce();
})();
