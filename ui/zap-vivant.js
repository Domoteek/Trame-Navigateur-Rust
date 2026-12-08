(function (regles) {
  /* Script vivant du zappeur, pose dans la page a chaque chargement (et a chaque nouvelle regle).
     Chaque regle : i (index), s (selecteur), t (condition de texte), h (titre vise), c (page :
     chemin exact), a (action), v (valeur).
     - masquer avec condition de texte (`t`) ou par titre (`h`) : le CSS ne lit pas un texte, on
       cache ici ;
     - `texte` : reecrit le texte de l'element (l'original est garde pour la page d'origine) ;
     - `replier` : le CSS replie, un premier clic deplie (le clic ne part pas vers la page) ;
     - pose sur <html> `data-trame-chemin` (la page ouverte) : le CSS d'une regle limitee a une
       page en depend, et YouTube change de page sans recharger ;
     - compte ce que chaque regle attrape, remonte a Trame (`zapCompte`) quand ca change ;
     - recommence quand la page ajoute du contenu (YouTube charge en continu), 700 ms au plus ;
     - `origine(true/false)` : montre la page sans les regles, le temps d'un appui ;
     - `montrer(i, mode)` : montre ce que cache la regle i, entoure (survol d'une ligne du panneau,
       appui sur l'œil), puis la remet (mode vide).
     Le texte est lu par `textContent` (pas `innerText`) : pas de calcul de mise en page, et un
     element deja cache garde son texte. Expression de fonction : Trame l'appelle avec les regles. */
  if (window.__trame_zap_vivant) {
    window.__trame_zap_vivant.montrer(null, "");
    window.__trame_zap_vivant.arreter();
  }
  const CACHE = "data-trame-zap-texte"; // valeur : l'index de la regle qui cache
  const REECRIT = "data-trame-zap-reecrit";
  const PRET = "data-trame-repli-pret";
  const MONTRE = "data-trame-montre";
  const CHEMIN = "data-trame-chemin";
  // La teinte de Trame (src/teinte.rs remplace __TRAME_TEINTE__ a l'injection), sinon le bleu.
  const ACCENT = (typeof __TRAME_TEINTE__ !== "undefined" && __TRAME_TEINTE__ && __TRAME_TEINTE__.accent) || "#60a5fa";
  const originaux = new WeakMap();
  let dernier = "";
  let minuterie = null;
  let enOrigine = false;
  let montree = null; // { i, mode }

  // Le titre visible d'un bloc : meme lecture que `titreDe` du selecteur (zap-choisir.js).
  const titreDe = (el) => {
    const t = el.querySelector && el.querySelector("h1, h2, h3, #title, #title-text, [id$='-title'], [class*='title']");
    const brut = (t && (t.getAttribute("title") || t.textContent)) || el.getAttribute("aria-label") || "";
    return brut.replace(/\s+/g, " ").trim().slice(0, 80);
  };

  const deplier = (e) => {
    const el = e.currentTarget;
    if (!el.hasAttribute("data-trame-deplie")) {
      el.setAttribute("data-trame-deplie", "1");
      e.preventDefault();
      e.stopPropagation();
    }
  };

  const cacher = (el, r) => {
    if (el.getAttribute(CACHE) === String(r.i)) return;
    el.setAttribute(CACHE, String(r.i));
    if (!(montree && montree.i === r.i)) el.style.setProperty("display", "none", "important");
  };

  const passer = () => {
    minuterie = null;
    const chemin = location.pathname;
    if (document.documentElement.getAttribute(CHEMIN) !== chemin) document.documentElement.setAttribute(CHEMIN, chemin);
    if (enOrigine) return;
    const comptes = [];
    for (const r of regles) {
      if (r.c && r.c !== chemin) {
        // Autre page du site (YouTube en change sans recharger) : on rend ce que cette regle
        // cachait elle-meme ; le CSS, lui, suit `data-trame-chemin`.
        for (const el of document.querySelectorAll(`[${CACHE}="${r.i}"]`)) {
          el.removeAttribute(CACHE);
          el.style.removeProperty("display");
        }
        comptes.push({ i: r.i, n: 0 });
        continue;
      }
      let liste;
      try {
        liste = document.querySelectorAll(r.s);
      } catch (e) {
        comptes.push({ i: r.i, n: 0 });
        continue;
      }
      let n = 0;
      if (r.h && !r.a) {
        for (const el of liste) {
          if (el.getAttribute(CACHE) === String(r.i) || titreDe(el) === r.h) {
            cacher(el, r);
            n++;
          }
        }
      } else if (r.t && !r.a) {
        for (const el of liste) {
          if (el.getAttribute(CACHE) === String(r.i) || (el.textContent || "").trim() === r.t) {
            cacher(el, r);
            n++;
          }
        }
      } else if (r.a === "texte") {
        for (const el of liste) {
          if (el.textContent !== r.v) {
            if (!originaux.has(el)) originaux.set(el, el.textContent);
            el.textContent = r.v;
            el.setAttribute(REECRIT, "1");
          }
          n++;
        }
      } else if (r.a === "replier") {
        for (const el of liste) {
          if (!el.hasAttribute(PRET)) {
            el.setAttribute(PRET, "1");
            el.addEventListener("click", deplier, true);
          }
          n++;
        }
      } else {
        n = liste.length;
      }
      comptes.push({ i: r.i, n });
    }
    const cle = JSON.stringify(comptes);
    if (cle !== dernier) {
      dernier = cle;
      try {
        window.ipc.postMessage(JSON.stringify({ m: "zapCompte", comptes }));
      } catch (e) {}
    }
  };

  // La page d'origine : feuille coupee, caches rendus visibles, textes d'origine remis.
  const origine = (voir) => {
    enOrigine = !!voir;
    const feuille = document.querySelector("style[data-trame-zap]");
    if (feuille) feuille.disabled = enOrigine;
    for (const el of document.querySelectorAll(`[${CACHE}]`)) {
      if (enOrigine) el.style.removeProperty("display");
      else el.style.setProperty("display", "none", "important");
    }
    for (const el of document.querySelectorAll(`[${REECRIT}]`)) {
      const avant = originaux.get(el);
      if (avant === undefined) continue;
      if (enOrigine) el.textContent = avant;
    }
    if (!enOrigine) passer();
  };

  // Montrer ce que cache une regle : la feuille l'ignore (`html[data-trame-montre~="i"]`, pose par
  // Trame dans chaque regle), un contour l'entoure, et le premier element vient a l'ecran au
  // besoin (seulement pour l'œil : un survol ne doit pas faire defiler la page).
  const montrer = (i, mode) => {
    const html = document.documentElement;
    let contour = document.querySelector("style[data-trame-zap-contour]");
    if (montree) {
      for (const el of document.querySelectorAll(`[${CACHE}="${montree.i}"]`)) el.style.setProperty("display", "none", "important");
    }
    montree = null;
    html.removeAttribute(MONTRE);
    if (contour) contour.textContent = "";
    if (i === null || i === undefined || !mode) return;
    const r = regles.find((x) => x.i === i);
    if (!r) return;
    montree = { i, mode };
    html.setAttribute(MONTRE, String(i));
    for (const el of document.querySelectorAll(`[${CACHE}="${i}"]`)) el.style.removeProperty("display");
    if (!contour) {
      contour = document.createElement("style");
      contour.setAttribute("data-trame-zap-contour", "1");
      contour.setAttribute("data-trame-ui", "");
      (document.head || html).appendChild(contour);
    }
    const sel = r.h || r.t ? `[${CACHE}="${i}"]` : `:is(${r.s})`;
    contour.textContent =
      `${sel} { outline: 3px solid ${ACCENT} !important; outline-offset: -3px !important;` +
      (mode === "survol" ? " opacity: .75 !important;" : "") + " }";
    if (mode === "oeil") {
      let premier = null;
      try { premier = document.querySelector(sel); } catch (e) {}
      if (premier) {
        const b = premier.getBoundingClientRect();
        if (b.bottom < 0 || b.top > innerHeight) premier.scrollIntoView({ block: "center", behavior: "smooth" });
      }
    }
  };

  const planifier = () => {
    if (!minuterie) minuterie = setTimeout(passer, 700);
  };
  const observateur = new MutationObserver(planifier);
  observateur.observe(document.documentElement, { childList: true, subtree: true });
  addEventListener("popstate", planifier);
  // Les regles ont pu changer (coupee, supprimee, renumerotee) : ce que l'ancien script cachait
  // lui-meme est rendu, puis recache par celui-ci s'il le faut.
  for (const el of document.querySelectorAll(`[${CACHE}]`)) {
    el.removeAttribute(CACHE);
    el.style.removeProperty("display");
  }
  window.__trame_zap_vivant = {
    arreter() {
      observateur.disconnect();
      removeEventListener("popstate", planifier);
      if (minuterie) clearTimeout(minuterie);
    },
    passer,
    origine,
    montrer,
  };
  passer();
})
