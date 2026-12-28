/* Trame — barre : Couture, extensions, telechargements, menu de la page.
   Suite de chrome.js (voir son en-tete : scripts classiques partageant leurs noms). */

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
let signaturePage = "";
let lecturesAttendues = false;
let panneauOuvert = false;
/* Numero de la derniere ouverture du panneau, renvoye par l'hote dans son etat. Un etat « ferme »
   parti AVANT l'ouverture arrivait apres elle : le menu d'un onglet se cachait et la barre restait
   agrandie, vide (clic droit, 2026-12-28). Un etat d'une ouverture precedente ne ferme donc rien. */
let numeroPanneau = 0;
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
  numeroPanneau += 1;
  // La mesure qui suit doit toujours partir, meme identique a la precedente : elle porte le numero,
  // et le message d'ouverture sans zone EFFACE la zone cote hote, qui replafonne alors la barre a
  // 72 % de la fenetre — rouvrir le meme menu le coupait net a mi-hauteur (2026-11-23, 0.4.57).
  derniereHauteur = 0;
  derniereCle = "";
  if (!panneauOuvert) {
    panneauOuvert = true;
    versHote({ m: "panneau", open: true, n: numeroPanneau });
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

/** La fenetre d'un favori enregistre ce qui a ete tape, quelle que soit la facon de la quitter
 *  (Entree, clic dans la page, autre menu) — sauf Echap et « Supprimer », qui l'ont videe. */
function garderFavoriOuvert() {
  if (!carteFavoriOuverte) return;
  const c = carteFavoriOuverte;
  carteFavoriOuverte = null;
  c.enregistrer();
}

function fermerPanneau() {
  garderFavoriOuvert();
  if (!panneauOuvert) return;
  versHote({ m: "panneau", open: false });
  rangerPanneau();
  champ().blur();
}

/** Oublie TOUT ce que le panneau montrait. Aussi quand c'est l'hote qui l'a ferme (clic dans la
 *  page) : `pageVisible` restait vrai, et les boutons « … » et puzzle croyaient ensuite refermer un
 *  menu deja ferme — ils ne repondaient plus du tout (Clement, 2026-12-28, 0.4.163). */
function rangerPanneau() {
  panneauOuvert = false;
  document.getElementById("panneau").hidden = true;
  document.getElementById("extensions").hidden = true;
  document.getElementById("menu-page").hidden = true;
  document.getElementById("menu-commandes").hidden = true;
  document.getElementById("calque-raccourcis").hidden = true;
  extensionsVisibles = false;
  pageVisible = false;
  commandesVisibles = false;
  calqueVisible = false;
}

function demander() {
  const q = champ().value.trim();
  rid += 1;
  versHote({ m: "requete", rid, q });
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
    versHote({ m: "panneau", open: true, n: numeroPanneau, hauteur: total, zone });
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
          versHote({ m: "ouvrir", action: { type: "commande", id: a.commande } });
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
    versHote(message);
    // Ouvrir quelque chose referme le menu ; epingler ou basculer le laisse ouvert, comme
    // dans Chrome, pour enchainer plusieurs reglages.
    if (
      [
        "nouvelOnglet", "chromePopup", "ouvrirReglages", "imprimer", "chercherPage", "guetPoser",
        "guetOuvrir", "rendezVous", "coteAvec", "coteFermer", "coteInverser", "lectureExclure",
        "endormir", "reveillerFond", "recharger", "rechargerSansCache", "tisser",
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
  // Le menu « … » aussi : passer de l'un a l'autre les empilait (2026-12-28).
  document.getElementById("menu-page").hidden = true;
  commandesVisibles = false;
  pageVisible = false;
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
      versHote({ m: "chromePopup", id: e.id });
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
      versHote({ m: "extensionBasculer", id: e.id, actif: !e.active });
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
  // Le panneau de droite sert aussi aux fenetres d'extension (Bitwarden) et au volet des
  // favoris : « Masquer » ne s'allume que pour son propre volet.
  allumer(
    "btn-zap",
    etat && etat.zap && etat.zap.ouvert && !etat.panneauExtension && !etat.voletFavoris
  );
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

  if (!s.panneau && panneauOuvert && s.panneauNumero === numeroPanneau) {
    garderFavoriOuvert();
    rangerPanneau();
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
  // Un menu rouvert repart replie : « Plus… », les rendez-vous et « Déplacer vers un fil » ne se souviennent
  // pas de l'ouverture precedente (comme les menus de Windows).
  replies = { plus: false, fils: false, rdv: false };
  // Un menu et le panneau d'une extension occupent le meme coin : sans cela, le panneau restait
  // ouvert SOUS le menu — deux popups de largeurs differentes superposes, d'ou l'effet de
  // decalage signale par Clement le 2026-12-13. Le bouton « … » ouvre ce menu-ci sans passer par
  // l'hote, donc la fermeture part d'ici (`chromePopup` sur le panneau ouvert le bascule). Pour un
  // clic droit dans le rail (`ancre`), l'hote l'a deja ferme : basculer le ROUVRIRAIT.
  if (!ancre && etat && etat.panneauExtension) versHote({ m: "chromePopup", id: etat.panneauExtension, menu: true });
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

