/* Trame — rail : liste des onglets, filtre, epingles, recents, ranger par site.
   Suite de chrome.js (voir son en-tete : scripts classiques partageant leurs noms). */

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
    versHote({ m: "filReplier", id: f.id, replie: false });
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
  versHote({ m: "filReplier", id: f.id, replie: !f.replie });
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
    versHote({ m: "fusionner", a: sug.a, b: sug.b });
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
  if (rendreLaMain && etat && etat.actif) versHote({ m: "activer", id: etat.actif });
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
        versHote({ m: "activer", id });
      } else if (champ.value.trim()) {
        versHote({ m: "coutureAvec", q: champ.value.trim() });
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
  b.onclick = () => versHote({ m: "coutureAvec", q });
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
    b.onclick = () => versHote({ m: "activer", id: o.id });
    b.oncontextmenu = (e) => {
      e.preventDefault();
      versHote({ m: "menuPage", id: o.id, y: Math.round(e.clientY) });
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
    versHote({ m: "rangerParSite", groupes });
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
    versHote({ m: "rangerParSiteDefaire" });
  };
}

/** Ferme les autres onglets ouverts sur exactement la même adresse que `o`, qui reste. */
function fermerCopies(o) {
  if (!etat) return;
  const autres = etat.onglets.filter((x) => x.url === o.url && x.id !== o.id);
  for (const x of autres) versHote({ m: "fermer", id: x.id });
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
      versHote({ m: "muet", id: o.id });
    };
    d.appendChild(son);
  }

  const fermer = elem("button", "fermer");
  fermer.title = "Fermer l'onglet";
  fermer.appendChild(icone("x", "petit"));
  fermer.onclick = (e) => {
    e.stopPropagation();
    versHote({ m: "fermer", id: o.id });
  };
  d.appendChild(fermer);

  // Maj+clic : a cote de la page affichee. Clic droit : le menu de cette page.
  d.onclick = (e) => versHote(e.shiftKey && !o.actif ? { m: "coteAvec", id: o.id } : { m: "activer", id: o.id });
  d.oncontextmenu = (e) => {
    e.preventDefault();
    // Hauteur du clic : le menu s'ouvre a cote de l'onglet, pas en haut a droite.
    versHote({ m: "menuPage", id: o.id, y: Math.round(e.clientY) });
  };
  d.title += "\nMaj+clic : à côté de la page affichée · clic droit : rendez-vous, déplacer, épingler…";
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
    versHote({ m: "ongletDeplacer", id: source, avant, fil: o.fil });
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
    plus.onclick = () => versHote({ m: "accesDepuisOnglet", actif: true, rail: true });
    plus.oncontextmenu = (e) => {
      e.preventDefault();
      versHote({ m: "nouvelOnglet" });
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
  b.onclick = () => versHote({ m: "accesOuvrir", url: a.url, nouveau: true });
  b.oncontextmenu = (e) => {
    e.preventDefault();
    if (window.innerWidth < 180) {
      // Rail replie : trop etroit pour le menu. La barre le dessine, colle au rail a la hauteur
      // de l'icone (l'hote relaie `menuAcces`). Avant, on ouvrait un Nouvel onglet a la place :
      // « le clic droit ne fonctionne pas » (Clement, 2026-11-23).
      versHote({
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
    versHote({ m: "accesOrdre", urls: ordre });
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
    versHote({ m: "accesOuvrir", url: a.url, nouveau: true });
  });
  ligne("Modifier le nom ou l'adresse…", () => formulaireAccesRail(m, a, fermer));
  ligne("Retirer du rail (reste sur le Nouvel onglet)", () => {
    fermer();
    versHote({ m: "accesRail", url: a.url, rail: false });
  });
  ligne("Supprimer l'accès rapide", () => {
    fermer();
    versHote({ m: "accesRetirer", url: a.url });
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
    versHote({ m: "accesEnregistrer", url, titre: iNom.value.trim(), groupe: a.groupe || "", rail: true, ancienne: a.url });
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

