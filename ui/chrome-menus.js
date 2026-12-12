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

