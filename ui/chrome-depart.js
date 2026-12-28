/* Trame — branchements et depart (le seul fichier qui lance quelque chose au chargement).
   Suite de chrome.js (voir son en-tete : scripts classiques partageant leurs noms). */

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

  document.getElementById("btn-retour").onclick = () => versHote({ m: "retour" });
  document.getElementById("btn-avant").onclick = () => versHote({ m: "avant" });
  document.getElementById("btn-recharger").onclick = () => versHote({ m: "recharger" });
  document.getElementById("btn-ext").onclick = () => {
    if (extensionsVisibles) {
      fermerPanneau();
      return;
    }
    ouvrirPanneau();
    signatureMenu = "";
    if (etat) rendreExtensions(etat);
  };
  document.getElementById("btn-reglages").onclick = () => versHote({ m: "ouvrirReglages" });
  // Clic droit sur l'étoile : le volet de tous les favoris (variante 2B, 2026-12-12).
  document.getElementById("btn-favori").oncontextmenu = (e) => {
    e.preventDefault();
    fermerPanneau();
    versHote({ m: "voletFavoris" });
  };
  document.getElementById("btn-favori").onclick = (e) => {
    e.stopPropagation();
    // Second clic sur l'etoile, fenetre ouverte : elle se referme (en gardant ce qui est tape).
    if (carteFavoriOuverte) {
      fermerPanneau();
      return;
    }
    versHote({ m: "favori" });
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
      versHote({ m: "favori" });
    } else if (ctrl && k === "p") {
      e.preventDefault();
      versHote({ m: "imprimer" });
    }
  });
  document.getElementById("btn-zap").onclick = () => versHote({ m: "zap" });
  document.getElementById("btn-aide").onclick = () => versHote({ m: "raccourci", action: "aide" });
  // La pastille VPN mène aux réglages du tunnel : c'est là qu'on l'allume, qu'on l'éteint ou
  // qu'on importe une configuration.
  document.getElementById("btn-vpn").onclick = () => versHote({ m: "ouvrirReglages", rubrique: "confidentialite" });
  document.getElementById("btn-dl").onclick = () => versHote({ m: "ouvrirTelechargements" });
  // Le panneau s'ouvre et se ferme a plusieurs endroits : on suit ses `hidden` pour allumer
  // le bon bouton, plutot que d'appeler marquerBoutons() partout.
  const panneau = document.getElementById("panneau");
  if (panneau) new MutationObserver(marquerBoutons).observe(panneau, { attributes: true, attributeFilter: ["hidden"], subtree: true });
  document.getElementById("btn-moteur").onclick = () => versHote({ m: "ouvrirReglages" });
  document.getElementById("btn-dossier-ext").onclick = () => versHote({ m: "dossierExtensions" });

  // Perdre le focus de la fenetre = clic dans la page : le panneau se referme. Mais l'hote redonne
  // le focus a la barre pour Ctrl+K, Ctrl+D ou Ctrl+/ : si elle l'avait deja, elle le perd et le
  // retrouve en quelques millisecondes, et refermait aussitot ce qui venait de s'ouvrir (mesures du
  // 2026-11-24 et du 2026-12-28). On attend donc de voir s'il revient — et un menu ouvert entre-temps
  // (clic droit dans le rail) n'est pas celui qu'on quittait.
  window.addEventListener("blur", () => {
    const quitte = numeroPanneau;
    setTimeout(() => {
      if (document.hasFocus()) return;
      if (panneauOuvert && numeroPanneau === quitte) fermerPanneau();
      // La saisie est abandonnee : le champ reprend l'adresse reelle de la page tout de suite,
      // sans attendre la prochaine poussee d'etat.
      const c = champ();
      if (document.activeElement === c) {
        c.blur();
        if (etat) c.value = etat.interne ? "" : etat.url;
      }
    }, 60);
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
      versHote({ m: "clicPage" });
    },
    true
  );

  document.getElementById("btn-nouvel").onclick = () => versHote({ m: "nouvelOnglet" });
  brancherFiltre();
  document.getElementById("btn-ranger-site").onclick = ouvrirRangerSite;
  document.getElementById("btn-recents").onclick = basculerRecents;
  // Clic droit sur le logo : la liste des commandes (elle ne s'affiche plus sous la barre vide).
  const marque = document.querySelector(".rail-tete .marque");
  if (marque) {
    marque.oncontextmenu = (e) => {
      e.preventDefault();
      // Rail replie (64 px) : trop etroit, la barre dessine le menu.
      versHote({ m: "menuCommandes", ici: window.innerWidth >= 180 });
    };
  }
  // Replier ou deplier le rail, a toute largeur de fenetre (choix retenu dans la session).
  const btnRail = document.getElementById("btn-rail");
  if (btnRail) btnRail.onclick = () => versHote({ m: "rail" });
  document.getElementById("btn-trame-vue").onclick = () => versHote({ m: "trame" });
  document.getElementById("btn-veille").onclick = () => versHote({ m: "endormirFroids" });
  // Navigation privee, depuis le pied du rail : meme message que Ctrl+Maj+N, qui reste le
  // raccourci pour qui le connait. L'entree existe pour qui ne le connait pas.
  document.getElementById("btn-prive").onclick = () => versHote({ m: "prive" });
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
    if (id) versHote({ m: "accesDepuisOnglet", onglet: id, rail: true });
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
      versHote({ m: "tisser", onglet: id, fil: 0 });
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
      montrer: (r, texte) => versHote({ m: "bulle", texte, y: Math.round(r.top) }),
      cacher: () => versHote({ m: "bulle" }),
    },
  });
} else {
  document.getElementById("barre").hidden = false;
  brancherBarre();
  // La barre ne fait que 45 a 85 px de haut : une bulle qui n'y tient pas (puces d'extensions,
  // barre sans rangee d'extensions) passe par la colonne du panneau — l'hote agrandit la barre
  // et ne decoupe que cette carte, la page reste visible et cliquable autour (`superposer`).
  // Les boutons de droite n'ont pas de bulle (demande de Clement, 2026-12-15) : elle recouvrait
  // les voisins, se deplacait, et l'agrandissement de la barre faisait scintiller la fenetre.
  TrameBulles.brancher({
    muets:
      "#btn-favori, #btn-vpn, #btn-aide, #btn-page, #btn-dl, #btn-ext, #btn-zap, #btn-reglages, " +
      ".pin-chip, .boutons-fenetre button",
    hote: {
      montrer(zone, hauteur) {
        if (panneauOuvert) return 0; // un vrai menu occupe deja la colonne
        // L'hote borne la hauteur a 150 px au moins : la carte va jusqu'en bas de cette bande.
        const bas = Math.max(150, zone.y + hauteur);
        versHote({ m: "panneau", open: true, zone, hauteur: bas });
        return bas;
      },
      cacher() {
        if (!panneauOuvert) versHote({ m: "panneau", open: false });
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
    versHote({ m: "pret", surface });
    if (essais > 20) clearInterval(minuteriePret);
  };
  const minuteriePret = setInterval(annonce, 700);
  annonce();
