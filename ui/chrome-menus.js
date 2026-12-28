/* Trame — menus : commandes (logo), acces, favoris, raccourcis.
   Suite de chrome.js (voir son en-tete : scripts classiques partageant leurs noms). */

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
    versHote({ m: "favoriRetirer", url: x.url });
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
    versHote({ m: "favoriEnregistrer", ancienne: x.url, url: x.url, titre, dossier });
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
  pied.onclick = () => { versHote({ m: "raccourci", action: "aide" }); fermerPanneau(); };
  zone.appendChild(pied);
  zone.hidden = false;
  calqueVisible = true;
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
    // Bornee a la place reelle (fenetre, 780 px au plus pour la barre), et defilante : sans cela
    // ses 843 px sortaient de toute fenetre plus basse (`outils/eprouver-menus.mjs`, 2026-11-24).
    const plafond = Math.min(780, (etat && etat.hauteurFenetre) || 780);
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
      versHote({ m: "ouvrir", action: { type: "commande", id: c.id } });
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

/* ------------------------------------- menu d'un onglet : la mise en page (2026-12-12)

   Constat de Clement : le clic droit sur un onglet ouvrait une colonne de 915 px dans une
   fenetre de 820 — il fallait faire defiler un menu pour atteindre « Fermer les autres du fil ».
   Chaque ligne portait sa phrase d'explication : 45 px au lieu de 30, pour la meme information.

   Disposition retenue (variante C de `docs/maquettes/menu-clic-droit.html`) : des sections
   courtes et nommees (L'onglet, Le garder, Ranger), les actions de la page, et UN repli
   « Plus… » pour la longue traine. L'explication d'une ligne s'affiche en bas du menu, au
   survol, une seule a la fois : elle ne coute plus 15 px par ligne mais 34 px par menu. */

/* Les trois blocs replies du menu d'un onglet. L'etat vit HORS du rendu : `rendreMenuPage`
   reconstruit la colonne a chaque changement d'etat, et un menu qui se referme sous le doigt
   serait pire qu'un menu long. Remis a zero a chaque ouverture (`ouvrirMenuPage`), comme les
   menus de Windows. */
let replies = { plus: false, fils: false, rdv: false };
let etatMenuPage = null; // le dernier etat recu, pour redessiner apres un depliage
let repliFrais = null; // le bloc qui vient d'etre deplie : on l'amene a l'ecran une fois

/** Une ligne de menu compacte : icone, libelle, raccourci a droite. `aide` s'affiche en bas du
 *  menu au survol — c'est la phrase qui prenait 15 px sur chaque ligne jusqu'au 2026-12-12. */
function lignePage(nom, aide, ic, message, classe, raccourci) {
  const ligne = elem("div", "menu-ligne" + (classe ? " " + classe : ""));
  if (aide) ligne.dataset.aide = aide;
  const f = document.createDocumentFragment();
  const boite = elem("span", "menu-icone page");
  boite.appendChild(icone(ic, "petit"));
  f.appendChild(boite);
  f.appendChild(elem("span", "n", nom));
  if (raccourci) f.appendChild(elem("span", "d", raccourci));
  const b = actionMenu("menu-principal", nom, message, f);
  // Pas d'infobulle native : elle s'affichait par-dessus la ligne du dessous (defaut vu sur la
  // capture de Clement, 2026-12-12) et le libelle est deja ecrit en clair.
  b.removeAttribute("title");
  ligne.appendChild(b);
  return ligne;
}

/** Meme ligne, mais l'action est locale (deplier un bloc, copier) : rien ne part a l'hote. */
function ligneBouton(nom, aide, ic, onClic, classe, raccourci) {
  const ligne = elem("div", "menu-ligne" + (classe ? " " + classe : ""));
  if (aide) ligne.dataset.aide = aide;
  const b = elem("button", "menu-principal");
  const boite = elem("span", "menu-icone page");
  boite.appendChild(icone(ic, "petit"));
  b.appendChild(boite);
  b.appendChild(elem("span", "n", nom));
  if (raccourci) b.appendChild(elem("span", "d", raccourci));
  b.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    onClic();
  });
  ligne.appendChild(b);
  return ligne;
}

/** Deplier ou replier un bloc du menu. La signature est remise a zero : `rendreMenuPage` doit
 *  reconstruire la colonne, l'etat pousse par l'hote n'ayant pas change. */
function basculerRepli(cle) {
  replies[cle] = !replies[cle];
  repliFrais = replies[cle] ? cle : null;
  signaturePage = "";
  if (etatMenuPage) rendreMenuPage(etatMenuPage);
}

/** La teinte d'un fil. Le modele n'en porte pas : elle se deduit du nom, donc elle est stable
 *  d'une ouverture a l'autre, et deux fils differents restent distincts a l'oeil. */
function teinteFil(f) {
  const base = (f && f.nom) || String((f && f.id) || "");
  let h = 0;
  for (let i = 0; i < base.length; i += 1) h = (h * 31 + base.charCodeAt(i)) % 360;
  return `hsl(${h} 42% 60%)`;
}

/** Une ligne de la liste des fils : point de couleur, nom, nombre d'onglets. */
function ligneFil(f, combien, ongletId) {
  const ligne = elem("div", "menu-ligne fil-ligne");
  ligne.dataset.aide = "Ranger cet onglet dans « " + f.nom + " »";
  const b = elem("button", "menu-principal");
  const point = elem("span", "point-fil");
  point.style.background = teinteFil(f);
  b.appendChild(point);
  b.appendChild(elem("span", "n", f.nom));
  if (combien) b.appendChild(elem("span", "d", String(combien)));
  b.addEventListener("pointerdown", (ev) => {
    if (ev.button !== 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    versHote({ m: "tisser", onglet: ongletId, fil: f.id });
    fermerPanneau();
  });
  ligne.appendChild(b);
  return ligne;
}

/** Un guet : son etat se lit en bas du menu (ancien → nouveau, introuvable, en cours). */
function ligneGuet(g) {
  let detail = g.texte;
  if (!g.vu && g.ancien) detail = g.ancien + " → " + g.texte;
  else if (g.enCours) detail = "relecture en cours… · " + g.texte;
  else if (g.echecs) detail = "élément introuvable (" + g.echecs + ") · dernier : " + g.texte;
  const ligne = elem("div", "menu-ligne guet" + (g.vu ? "" : " change"));
  ligne.dataset.aide = detail;
  const b = actionMenu("menu-principal", "Ouvrir la page guettée", { m: "guetOuvrir", id: g.id });
  b.appendChild(elem("span", "n", g.libelle));
  ligne.appendChild(b);
  ligne.appendChild(actionMenu("menu-epingle", "Relire maintenant", { m: "guetRelire", id: g.id }, icone("reload", "petit")));
  ligne.appendChild(actionMenu("menu-epingle", "Ne plus guetter", { m: "guetRetirer", id: g.id }, icone("x", "petit")));
  return ligne;
}

/** La ligne d'aide du bas : l'explication de la ligne survolee, le titre entier au repos. */
function ligneAide(repos) {
  const aide = elem("div", "menu-aide");
  aide.appendChild(icone("aide", "petit"));
  aide.appendChild(elem("span", "t", repos));
  return aide;
}

/** « Copier l'adresse » / « Copier le titre » : la copie se fait dans la barre (ce document),
 *  pas dans l'hote. */
function ligneCopier(nom, texte, ic, dit) {
  return ligneBouton(nom, texte, ic, () => {
    const fini = () => {
      fermerPanneau();
      toast(dit);
    };
    const secours = () => {
      const t = document.createElement("textarea");
      t.value = texte;
      document.body.appendChild(t);
      t.select();
      try {
        document.execCommand("copy");
      } catch (e) {
        /* presse-papiers refuse : le toast le dira quand meme */
      }
      t.remove();
      fini();
    };
    if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(texte).then(fini, secours);
    else secours();
  });
}

function puces(liste) {  const zone = elem("div", "menu-puces");
  for (const p of liste) {
    const b = actionMenu("puce" + (p.classe ? " " + p.classe : ""), p.titre || p.t, p.message);
    b.textContent = p.t;
    zone.appendChild(b);
  }
  return zone;
}

/** Rendez-vous et fermeture programmee d'un onglet, affiche ou non (demande de Clement, 2026-12-28 :
 *  ils etaient au fond de « Plus… », et seulement pour la page affichee). */
function blocRendezVous(actif) {
  const bloc = elem("div", "menu-bloc rdv");
  bloc.appendChild(elem("div", "menu-sous", "Rendez-vous — l'onglet revient tout seul"));
  bloc.appendChild(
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
  bloc.appendChild(elem("div", "menu-sous", "Fermer tout seul"));
  bloc.appendChild(puces(fermetures));
  return bloc;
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
  const fils = s.fils || [];
  // Utile des deux cotes du menu (page affichee ou onglet du rail) : le cote a cote nomme ses
  // pages par leur titre.
  const titreCourt = (o, max) => {
    const t = (o && (o.titre || o.urlCourte)) || "cette page";
    const n = max || 32;
    return t.length > n ? t.slice(0, n - 1) + "…" : t;
  };
  const parId = (id) => onglets.find((o) => o.id === id) || {};
  // `replies` fait partie de la signature : deplier un bloc doit redessiner la colonne.
  const signature = JSON.stringify([
    c, actif.id, actif.fermeture, actif.titre, actif.eveille, actif.muet, actif.fil, actif.epingle,
    fils.map((f) => [f.id, f.nom]), s.url, surPage, actif.ancre, actif.alire, replies,
  ]);
  if (signature === signaturePage && zone.childElementCount) return;
  signaturePage = signature;
  etatMenuPage = s;
  zone.textContent = "";
  const colonne = elem("div", "menu-colonne page");
  zone.appendChild(colonne);

  const titreComplet = actif.titre || actif.urlCourte || "";
  const auRepos = titreComplet || "Survolez une ligne : son explication s'affiche ici.";

  // ------------------------------------------------------------------- en-tete
  // L'identite de l'onglet : son titre sur UNE ligne (il etait donne en entier et mangeait trois
  // lignes du menu), son site, et le fil ou il est range — on le sait avant de le ranger
  // ailleurs. Le titre entier se relit en bas, dans la ligne d'aide.
  const tete = elem("div", "menu-tete onglet");
  const identite = elem("div", "tete-onglet");
  identite.appendChild(elem("div", "titre-onglet", titreComplet || "Cette page"));
  const sousTitre = elem("div", "sous-onglet");
  let hote = "";
  try {
    hote = new URL(actif.url || "").hostname.replace(/^www\./, "");
  } catch (_) {
    hote = "";
  }
  sousTitre.appendChild(elem("span", "hote", hote || "page interne"));
  const filActuel = fils.find((f) => f.id === actif.fil);
  if (filActuel) {
    const chip = elem("span", "fil-chip");
    const point = elem("span", "point-fil");
    point.style.background = teinteFil(filActuel);
    chip.appendChild(point);
    chip.appendChild(document.createTextNode(filActuel.nom));
    sousTitre.appendChild(chip);
  }
  identite.appendChild(sousTitre);
  tete.appendChild(identite);
  colonne.appendChild(tete);

  const dansLeFil = actif.id ? onglets.filter((o) => o.fil === actif.fil && o.id !== actif.id).length : 0;
  // Cote a cote : la paire affichee, ou rien.
  const paire = c.cote && c.cote.affiche ? c.cote : null;

  if (actif.id) {
    // ----------------------------------------------------------------- L'onglet
    colonne.appendChild(elem("div", "menu-section", "L'onglet"));
    colonne.appendChild(
      actif.eveille
        ? lignePage(
            "Mettre en veille",
            surPage ? "libère sa mémoire ; on passe à l'onglet précédent" : "libère sa mémoire, rien n'est fermé",
            "sleep",
            { m: "endormir", id: actif.id }
          )
        : lignePage("Réveiller", "recharge la page en arrière-plan, sans l'afficher", "reload", { m: "reveillerFond", id: actif.id })
    );
    colonne.appendChild(lignePage("Recharger", "recharge la page", "reload", { m: "recharger", id: actif.id }, "", "F5"));
    colonne.appendChild(
      actif.muet
        ? lignePage("Remettre le son", "cet onglet joue de nouveau", "son", { m: "muet", id: actif.id }, "on")
        : lignePage("Couper le son", "cet onglet seulement", "muet", { m: "muet", id: actif.id })
    );
    colonne.appendChild(lignePage("Dupliquer l'onglet", "la même page, dans le même fil, juste à côté", "plus", { m: "dupliquer", id: actif.id }));
    colonne.appendChild(
      lignePage(
        "Fermer l'onglet",
        surPage ? "la page affichée · Ctrl+Maj+T la rouvre" : "sans l'afficher · Ctrl+Maj+T le rouvre",
        "x",
        { m: "fermer", id: actif.id },
        "danger",
        "Ctrl+W"
      )
    );

    // ------------------------------------------------------------- Le garder
    colonne.appendChild(elem("div", "menu-section", "Le garder"));
    colonne.appendChild(
      actif.epingle
        ? lignePage("Désépingler", "l'onglet retourne dans son fil", "pin", { m: "epingler", id: actif.id, actif: false }, "on")
        : lignePage("Épingler", "une tuile en haut du rail, toujours ouverte, jamais fermée par erreur", "pin", { m: "epingler", id: actif.id, actif: true })
    );
    // L'ancre n'a plus de sens sur un epingle : il ne s'endort deja jamais.
    if (!actif.epingle) {
      colonne.appendChild(
        actif.ancre
          ? lignePage("Détacher", "l'onglet redevient sensible à la veille", "cible", { m: "ancrer", id: actif.id, actif: false }, "on")
          : lignePage("Ancrer", "cet onglet ne refroidit jamais, il reste éveillé", "cible", { m: "ancrer", id: actif.id, actif: true })
      );
    }
    colonne.appendChild(
      actif.alire
        ? lignePage("Retirer de « à lire »", "l'onglet redevient une page comme les autres", "livre", { m: "alire", id: actif.id, actif: false }, "on")
        : lignePage("À lire plus tard", "le garde hors de la veille, pour y revenir", "livre", { m: "alire", id: actif.id, actif: true })
    );

    if (/^https?:/.test(actif.url || "")) {
      colonne.appendChild(
        ligneBouton(
          "Rendez-vous, fermeture programmée",
          replies.rdv ? "referme les échéances" : "l'onglet revient, ou se ferme, tout seul à l'heure dite",
          "chevron",
          () => basculerRepli("rdv"),
          "repli rdv" + (replies.rdv ? " ouvert" : ""),
          actif.fermeture ? "se ferme à " + heure(actif.fermeture) : ""
        )
      );
      if (replies.rdv) colonne.appendChild(blocRendezVous(actif));
    }

    // ----------------------------------------------------------------- Ranger
    const autres = fils.filter((f) => f.id !== actif.fil);
    colonne.appendChild(elem("div", "menu-section", "Ranger"));
    colonne.appendChild(
      ligneBouton(
        "Déplacer vers un fil",
        replies.fils ? "referme la liste des fils" : "range cet onglet dans un autre fil",
        "chevron",
        () => basculerRepli("fils"),
        "repli" + (replies.fils ? " ouvert" : ""),
        autres.length ? String(autres.length) : ""
      )
    );
    // La liste des fils se deplie ICI, dans le menu : elle a sa propre hauteur (huit fils
    // visibles, le reste defile) pour que treize fils n'allongent pas le menu de 400 px.
    if (replies.fils) {
      const blocFils = elem("div", "menu-bloc fils");
      if (autres.length) {
        for (const f of autres) {
          blocFils.appendChild(ligneFil(f, onglets.filter((o) => o.fil === f.id).length, actif.id));
        }
      } else {
        blocFils.appendChild(elem("div", "menu-vide", "Aucun autre fil : celui-ci est le seul."));
      }
      blocFils.appendChild(
        ligneBouton(
          "Nouveau fil avec cet onglet",
          "ouvre un fil neuf, nommé d'après le site",
          "plus",
          () => {
            versHote({ m: "tisser", onglet: actif.id, fil: 0 });
            fermerPanneau();
          },
          "neuf"
        )
      );
      colonne.appendChild(blocFils);
    }
    if (actif.url && /^https?:/.test(actif.url)) {
      // Un site, pas une page : c'est ce que la bande du rail et le Nouvel onglet attendent.
      colonne.appendChild(lignePage("Ajouter le site aux accès rapides", "le site, pas cette page", "points", { m: "accesDepuisOnglet", onglet: actif.id }));
    }
  }

  // ---------------------------------------------------------------- La page
  if (surPage && c.pageWeb) {
    colonne.appendChild(elem("div", "menu-section", "La page"));
    colonne.appendChild(
      lignePage(
        c.favori ? "Modifier le favori" : "Ajouter aux favoris",
        c.favori ? "nom, dossier, suppression" : "garder cette page pour y revenir",
        "etoile",
        { m: "favori" },
        c.favori ? "on" : "",
        c.favori ? "" : "Ctrl+D"
      )
    );
    colonne.appendChild(lignePage("Imprimer ou enregistrer en PDF", "l'aperçu d'impression", "imprimer", { m: "imprimer" }, "", "Ctrl+P"));
    colonne.appendChild(lignePage("Chercher dans la page", "surligne les occurrences", "search", { m: "chercherPage" }, "", "Ctrl+F"));
  }

  // ------------------------------------------------------------ Cote a cote
  // Cette section ne s'affiche QUE quand elle sert (une paire affichee, ou un onglet du rail a
  // placer) : elle reste donc hors du repli, sinon on ne saurait pas qu'elle existe. Sans
  // paire, « À gauche » et « À droite » sont dans « Plus… ».
  if (paire) {
    colonne.appendChild(elem("div", "menu-section", "Côte à côte"));
    if (!surPage) {
      if (actif.id && actif.id !== paire.gauche && actif.id !== paire.droite) {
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
    } else {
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
    }
  }

  // ------------------------------------------------------------------ Plus…
  // La longue traine, derriere UNE ligne : c'est ce repli qui ramene le menu de 915 px a sept
  // cents, et supprime le defilement. Rien n'est retire : tout est la, un clic plus loin.
  colonne.appendChild(
    ligneBouton(
      "Plus…",
      replies.plus ? "referme les actions de la page, de la fenêtre et de l'aide" : "actions de la page, de la fenêtre et de l'aide",
      "points",
      () => basculerRepli("plus"),
      "repli plus" + (replies.plus ? " ouvert" : "")
    )
  );
  if (replies.plus) {
    const bloc = elem("div", "menu-bloc plus");
    if (actif.id && dansLeFil > 0) {
      bloc.appendChild(lignePage("Fermer les autres du fil", `${dansLeFil} autre(s) · Ctrl+Maj+T les rouvre`, "x", { m: "fermerAutres", id: actif.id }, "danger"));
    }
    if (actif.url && /^(https?|file):/.test(actif.url)) bloc.appendChild(ligneCopier("Copier l'adresse", actif.url, "external", "Adresse copiée."));
    if (actif.titre) bloc.appendChild(ligneCopier("Copier le titre", actif.titre, "livre", "Titre copié."));
    if (surPage && c.pageWeb) {
      bloc.appendChild(
        lignePage("Recharger sans le cache", "retélécharge tout, images comprises", "reload", { m: "rechargerSansCache", id: actif.id }, "", "Ctrl+F5")
      );
      bloc.appendChild(
        lignePage("Ouvrir en navigation privée", "Ctrl+Maj+N · rien n'est gardé, ni onglets, ni historique, ni cookies", "masque", { m: "prive" })
      );
      if (actif.id && /^https?:/.test(actif.url || "")) {
        let site = "";
        try {
          site = new URL(actif.url).hostname.replace(/^www\./, "");
        } catch (_) {
          site = "";
        }
        bloc.appendChild(
          lignePage(
            "Effacer les cookies de ce site",
            (site ? site + " · " : "") + "vous déconnecte de ce site, qui redemandera votre choix de cookies",
            "x",
            { m: "effacerCookiesSite", onglet: actif.id }
          )
        );
      }
      // Guetteur
      bloc.appendChild(elem("div", "menu-sous", "Guetteur — prévient quand un élément change"));
      bloc.appendChild(lignePage("Guetter un élément de cette page", "un prix, un stock, un résultat…", "cible", { m: "guetPoser" }));
      for (const g of c.guets || []) bloc.appendChild(ligneGuet(g));
      // Memoire de lecture
      bloc.appendChild(elem("div", "menu-sous", "Mémoire de lecture"));
      if (!(s.reglages && s.reglages.memoireLecture)) {
        bloc.appendChild(lignePage("Activer la mémoire de lecture", "retrouver une page par une phrase lue", "livre", { m: "memoireLecture", actif: true }));
      } else if (c.pageWeb && !c.lectureExclu) {
        bloc.appendChild(lignePage("Ne jamais garder ce site", "et effacer ce qui en a été gardé", "livre", { m: "lectureExclure" }));
      } else {
        bloc.appendChild(elem("div", "menu-astuce", "Ce site n'est jamais gardé (Réglages pour changer)."));
      }
    }
    // Cote a cote sans paire : l'onglet du rail vise, ou le dernier regarde, prend une des places.
    if (!paire) {
      const aPlacer = surPage ? c.precedent : actif;
      if (aPlacer && aPlacer.id && affiche.id && aPlacer.id !== affiche.id) {
        bloc.appendChild(elem("div", "menu-sous", "Côte à côte"));
        bloc.appendChild(
          lignePage("À gauche", `« ${titreCourt(aPlacer)} » à gauche, « ${titreCourt(affiche)} » à droite`, "cote", { m: "coteAvec", id: aPlacer.id, cote: "gauche" })
        );
        bloc.appendChild(
          lignePage("À droite", `« ${titreCourt(aPlacer)} » à droite, « ${titreCourt(affiche)} » à gauche · Maj+clic fait pareil`, "cote", {
            m: "coteAvec",
            id: aPlacer.id,
            cote: "droite",
          })
        );
      }
      if (surPage) bloc.appendChild(elem("div", "menu-astuce", "Dans la barre d'adresse : Alt+Entrée ouvre dans un nouvel onglet de ce fil, Maj+Entrée à côté de cette page."));
    }
    if (!surPage) {
      bloc.appendChild(elem("div", "menu-astuce", "Clic sur l'onglet pour l'afficher : favori, impression et guet s'y trouvent."));
    }
    bloc.appendChild(lignePage("Historique", "Ctrl+H · les pages visitées, jour par jour", "horloge", { m: "raccourci", action: "historique" }));
    bloc.appendChild(elem("div", "menu-sous", "Aide"));
    bloc.appendChild(lignePage("Notice de Trame", "F1 · tous les raccourcis : Ctrl+/", "aide", { m: "raccourci", action: "aide" }));
    bloc.appendChild(lignePage("Nouveautés", "ce qui a changé, version par version", "etoile", { m: "raccourci", action: "nouveautes" }));
    colonne.appendChild(bloc);
  }

  // ------------------------------------------------------------- la ligne d'aide
  // L'explication de la ligne survolee, une seule a la fois. Au repos : le titre entier, que
  // l'en-tete tronque a une ligne.
  const aide = ligneAide(auRepos);
  colonne.appendChild(aide);
  const texteAide = aide.querySelector(".t");
  colonne.addEventListener("pointerover", (e) => {
    const l = e.target && e.target.closest ? e.target.closest(".menu-ligne") : null;
    const dit = l && l.dataset.aide;
    texteAide.textContent = dit || auRepos;
    aide.classList.toggle("actif", !!dit);
  });
  colonne.addEventListener("pointerleave", () => {
    texteAide.textContent = auRepos;
    aide.classList.remove("actif");
  });

  placerMenuPage();
  ajusterHauteur();

  // Un bloc qu'on vient de deplier doit se voir : quand le menu est plein, il defile, et le bloc
  // s'ouvrait sous la ligne de flottaison (constat a la mesure du 2026-12-12).
  if (repliFrais) {
    const cle = repliFrais;
    repliFrais = null;
    const bloc = colonne.querySelector(".menu-bloc." + cle);
    if (bloc) bloc.scrollIntoView({ block: "nearest" });
  }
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
    // Sous le bouton « … » : l'hote accorde 780 px au plus a la barre, et jamais plus que la
    // fenetre. La hauteur maximale ne suit pas 100vh : la barre, encore basse a l'ouverture,
    // bridait le menu a quelques lignes. Mais supposer 720 px coupait le bas du menu (son
    // « Côte à côte → Quitter ») dans une fenetre plus basse, sans defilement possible (2026-11-24).
    const plafond = Math.min(780, (etat && etat.hauteurFenetre) || 780);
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
    // Place reelle : jusqu'au bas de la fenetre (ancre) ou jusqu'aux 780 px de la barre.
    const haut = colonne.getBoundingClientRect().top;
    const limite = Math.max(160, (ancreMenu ? ancreMenu.h : 780) - haut - 8);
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
  versHote(m ? { m: "ouvrir", action: item.action, mode: m } : { m: "ouvrir", action: item.action });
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
  if (valeur) versHote(m ? { m: "naviguer", url: valeur, mode: m } : { m: "naviguer", url: valeur });
  fermerPanneau();
}

