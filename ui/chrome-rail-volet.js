/* Trame — rail : ranger les groupes, rendu du rail, volet (capsules, rendez-vous, revue).
   Suite de chrome.js (voir son en-tete : scripts classiques partageant leurs noms). */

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
  versHote({ m: "filDeplacer", id: range.id, avant: cible.avant });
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
      versHote({ m: "nouvelOnglet", fil: f.id });
    };
    outils.appendChild(ajouter);
    const cloisonner = elem("button", f.cloison ? "on" : "");
    cloisonner.title = f.cloison
      ? "Décloisonner : rejoindre le profil principal (connexions et extensions partagées)"
      : "Cloisonner : connexions, cookies et extensions à part pour ce fil";
    cloisonner.appendChild(icone("bouclier", "petit"));
    cloisonner.onclick = (e) => {
      e.stopPropagation();
      versHote({ m: "filCloisonner", fil: f.id, actif: !f.cloison });
    };
    outils.appendChild(cloisonner);
    const sceller = elem("button");
    sceller.title = "Sceller ce fil en capsule";
    sceller.appendChild(icone("capsule", "petit"));
    sceller.onclick = (e) => {
      e.stopPropagation();
      versHote({ m: "sceller", fil: f.id });
    };
    outils.appendChild(sceller);
    const fermerFil = elem("button");
    fermerFil.title = "Fermer tous les onglets de ce fil";
    fermerFil.appendChild(icone("x", "petit"));
    fermerFil.onclick = (e) => {
      e.stopPropagation();
      versHote({ m: "filFermer", id: f.id });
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
      if (id) versHote({ m: "tisser", onglet: id, fil: f.id });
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
    if (garder) versHote({ m: "filRenommer", id: fil.id, nom: nouveau });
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
        versHote({ m: "rendezVousMaintenant", id: o.id });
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
      versHote({ m: "capsuleOuvrir", chemin: c.chemin });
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
        versHote({ m: "fermer", id: o.id });
      };
      ligne.appendChild(fermer);
      ligne.title = "Cliquer la ligne pour ouvrir l'onglet et juger sur pièce";
      txt.onclick = () => versHote({ m: "activer", id: o.id });
      bloc.appendChild(ligne);
    }

    // Le geste par paquet n'est propose que si TOUT le fil est dans la liste : sceller un fil
    // emporte tous ses onglets, et fermer un fil aussi. Sur un fil a moitie vivant, ce serait
    // une surprise.
    if (g.complet) {
      const actions = elem("div", "revue-actions");
      const sceller = elem("button", "revue-bouton", "sceller le fil");
      sceller.title = `Sceller « ${g.fil.nom} » en capsule : les ${g.total} onglets partent dans un fichier, et reviennent d'un clic`;
      sceller.onclick = () => versHote({ m: "sceller", fil: g.fil.id });
      actions.appendChild(sceller);
      const tout = elem("button", "revue-bouton rouge", g.total === 1 ? "fermer l'onglet" : `fermer les ${g.total}`);
      tout.title = `Fermer les ${g.total} onglets de « ${g.fil.nom} »`;
      tout.onclick = () => versHote({ m: "filFermer", id: g.fil.id });
      actions.appendChild(tout);
      bloc.appendChild(actions);
    }
    corps.appendChild(bloc);
  }
}



