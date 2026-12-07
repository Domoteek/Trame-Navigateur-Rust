// Nuit douce — garde-fou et fonds peints par le site.
//
// 1. Garde-fou. Une feuille injectee ne sait pas si la page est deja sombre : deux
//    assombrissements superposes donnent des aplats noirs illisibles. On mesure donc le fond
//    REELLEMENT visible (sous quelques points de l'ecran, en remontant jusqu'au premier fond
//    opaque, puis le fond du canevas), notre feuille coupee le temps de la mesure. Page deja
//    sombre : la feuille est coupee et les marques retirees. La mesure est refaite quand la page
//    change de classe sur html/body (un site qui bascule lui-meme clair/sombre) : la feuille se
//    rallume si la page redevient claire.
//    Avant la 1.2.0, on lisait le fond de body... APRES l'injection de notre feuille, qui le peint
//    justement en sombre : Nuit douce se retirait presque partout, et un site qui peint son fond
//    sur un conteneur n'etait pas vu.
//
// 2. Fonds peints par le site. Un element au fond opaque, tres clair et gris (luminance > 0,8,
//    presque sans teinte) est marque : la feuille l'assombrit (« page » s'il couvre l'ecran,
//    « carte » sinon). Un accent (jaune #FFC629, bandeau colore) n'est jamais touche. Un element
//    sans fond n'est jamais touche non plus (Wikipedia : pas d'aplats).
//
// 3. Texte. Selon le fond vraiment derriere lui : texte sombre sur fond devenu sombre -> clair
//    (gris) ou eclairci dans sa teinte (texte colore) ; texte rendu clair sur un fond reste
//    clair -> sombre.
//
// 4. Le reste du decor : bordures claires assombries (jamais une bordure transparente), icones
//    en masque (`mask-image`, leur couleur est leur fond) eclaircies, degrades blancs des
//    pseudo-elements (fondu en bas d'un menu) retires. Un element en melange `multiply` (Amazon :
//    photos a fond blanc, cartes entieres avec leurs etiquettes) repasse en melange normal sur un
//    fond devenu sombre : « multiplie » par du sombre, il devenait sombre (photos voilees, texte
//    blanc des etiquettes rouges devenu rouge fonce).
//
// Les applications (React, Vue…) changent leurs classes et ajoutent des noeuds apres coup : un
// MutationObserver (noeuds ajoutes, attribut `class`) re-traite les sous-arbres touches, par lots.
// Chaque traitement lit tout, puis ecrit tout (pas de recalcul de style a chaque element).

(function () {
  const ID = chrome.runtime.id;
  const FOND = "data-nuit-douce-fond";
  const TEXTE = "data-nuit-douce-texte";
  const TEINTE = "--nuit-douce-teinte";
  const BORD = "data-nuit-douce-bord";
  const ICONE = "data-nuit-douce-icone";
  const DEGRADE = "data-nuit-douce-degrade";
  const MELANGE = "data-nuit-douce-melange";
  const MARQUES = [FOND, TEXTE, BORD, ICONE, DEGRADE, MELANGE];
  // Melanges qui assombrissent : sur un fond devenu sombre, tout ce qu'ils touchent devient sombre.
  const MELANGES_SOMBRES = new Set(["multiply", "darken", "color-burn"]);
  const SELECTEUR = MARQUES.map((m) => "[" + m + "]").join(",");
  const IGNORES = new Set(["SCRIPT", "STYLE", "LINK", "META", "HEAD", "TITLE", "NOSCRIPT", "TEMPLATE", "VIDEO", "CANVAS", "IFRAME", "SOURCE", "BR", "HTML", "BODY"]);
  const BLANC = { r: 255, g: 255, b: 255, a: 1 };

  const feuilles = () => [...document.querySelectorAll('style[data-trame-ext="' + ID + '"]')];

  function couleur(c) {
    const n = String(c).match(/[\d.]+/g);
    if (!n || n.length < 3) return null;
    return { r: +n[0], g: +n[1], b: +n[2], a: n.length > 3 ? +n[3] : 1 };
  }
  // Luminance (poids WCAG), ramenee dans [0, 1].
  const luminance = (c) => (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) / 255;
  const teinte = (c) => (Math.max(c.r, c.g, c.b) - Math.min(c.r, c.g, c.b)) / 255;
  const opaque = (c) => c && c.a >= 0.6;

  // Premier fond opaque en remontant depuis `el`. Rien jusqu'a html : le fond du canevas, qui
  // est celui de body quand html est transparent (propagation CSS), sinon blanc. Un body court
  // laisse `elementFromPoint` sur html : sans cette regle, une page sombre par body passait claire.
  //
  // Un element que nous avons marque vaut la couleur que la feuille lui donne, pas sa valeur
  // calculee : un site en `transition-all` (cartes de l'estimateur de clem-informatique.com) est
  // encore en plein fondu vers le sombre au moment de la lecture, et son texte etait juge sur un
  // fond clair.
  const FONDS_MARQUES = { page: { r: 15, g: 19, b: 25, a: 1 }, carte: { r: 24, g: 32, b: 43, a: 1 } };
  function fondSous(el, memo) {
    const chemin = [];
    let trouve = null;
    for (let n = el; n && n.nodeType === 1; n = n.parentElement) {
      if (memo && memo.has(n)) {
        trouve = memo.get(n);
        break;
      }
      chemin.push(n);
      const marque = n.getAttribute(FOND);
      if (marque && FONDS_MARQUES[marque] && !mesureEnCours) {
        trouve = FONDS_MARQUES[marque];
        break;
      }
      const c = couleur(getComputedStyle(n).backgroundColor);
      if (opaque(c)) {
        trouve = c;
        break;
      }
    }
    if (!trouve) {
      const corps = document.body && couleur(getComputedStyle(document.body).backgroundColor);
      trouve = opaque(corps) ? corps : BLANC;
    }
    if (memo) chemin.forEach((n) => memo.set(n, trouve));
    return trouve;
  }

  // Le fond que l'on VOIT, notre feuille coupee : mediane de quelques points de l'ecran.
  let mesureEnCours = false;
  function fondVisible() {
    mesureEnCours = true;
    const liste = feuilles();
    const avant = liste.map((s) => s.disabled);
    liste.forEach((s) => (s.disabled = true));
    try {
      const l = innerWidth, h = innerHeight;
      const points = [[l / 2, h / 2], [l / 2, h / 4], [l / 4, h * 0.6], [l * 0.75, h * 0.6], [l / 2, h * 0.85]];
      const mesures = points
        .map(([x, y]) => document.elementFromPoint(x, y))
        .map((el) => luminance(fondSous(el || document.body || document.documentElement)))
        .sort((a, b) => a - b);
      return mesures[Math.floor(mesures.length / 2)];
    } finally {
      liste.forEach((s, i) => (s.disabled = avant[i]));
      mesureEnCours = false;
    }
  }

  // Un element a-t-il du texte a lui (pas seulement celui de ses enfants) ?
  function aDuTexte(el) {
    for (const n of el.childNodes) if (n.nodeType === 3 && n.nodeValue.trim()) return true;
    return false;
  }

  function retirerMarques(racine) {
    racine.querySelectorAll(SELECTEUR).forEach(effacer);
  }

  function effacer(el) {
    for (const m of MARQUES) el.removeAttribute(m);
    if (el.style.getPropertyValue(TEINTE)) el.style.removeProperty(TEINTE);
  }

  // Une bordure visible et claire (les bordures transparentes restent transparentes : la 1.1.0
  // les colorait toutes, d'ou des carres autour des boutons discrets de Wikipedia).
  function bordClair(cs) {
    for (const cote of ["Top", "Right", "Bottom", "Left"]) {
      if (parseFloat(cs["border" + cote + "Width"]) <= 0) continue;
      const c = couleur(cs["border" + cote + "Color"]);
      if (opaque(c) && luminance(c) > 0.6 && teinte(c) < 0.15) return true;
    }
    return false;
  }

  // Un degrade clair (fondu blanc en bas d'un menu) : toutes ses couleurs tres claires.
  function degradeClair(image) {
    if (!image || image.indexOf("gradient") < 0) return false;
    const couleurs = image.match(/rgba?\([^)]*\)/g) || [];
    return couleurs.length > 0 && couleurs.every((t) => {
      const c = couleur(t);
      return c && (c.a < 0.05 || (luminance(c) > 0.8 && teinte(c) < 0.15));
    });
  }

  let actif = true;

  function traiter(racine) {
    if (!actif || !racine || racine.nodeType !== 1) return;
    // Les elements de Trame (selecteur du zappeur, propositions, cartes) ne sont jamais retouches.
    if (racine.closest && racine.closest("[data-trame-ui]")) return;
    const elements = [racine, ...racine.querySelectorAll("*")].filter(
      (el) => !IGNORES.has(el.tagName.toUpperCase()) && !el.hasAttribute("data-trame-ui") && !(el.id && el.id.startsWith("trame-")) && !el.closest("[data-trame-ui]")
    );
    // Ecriture : on repart de zero (le site a pu changer ses fonds depuis le dernier passage).
    for (const el of elements) effacer(el);
    // Lecture : les fonds clairs peints par le site, les bordures claires, les degrades clairs
    // des pseudo-elements, les icones dessinees en masque.
    const vue = innerWidth * innerHeight;
    const ecritures = [];
    const icones = [];
    const melanges = [];
    for (const el of elements) {
      const cs = getComputedStyle(el);
      if (bordClair(cs)) ecritures.push([el, BORD, "1"]);
      if (MELANGES_SOMBRES.has(cs.mixBlendMode)) melanges.push(el);
      const pseudos = [];
      for (const [p, nom] of [["::before", "avant"], ["::after", "apres"]]) {
        const ps = getComputedStyle(el, p);
        if (ps.content !== "none" && degradeClair(ps.backgroundImage)) pseudos.push(nom);
      }
      if (pseudos.length) ecritures.push([el, DEGRADE, pseudos.join(" ")]);
      const c = couleur(cs.backgroundColor);
      const masque = cs.webkitMaskImage || cs.maskImage;
      if (masque && masque !== "none") {
        // Icone : sa « couleur » est son fond. Sombre, elle disparait sur un fond assombri.
        if (opaque(c) && luminance(c) < 0.35) icones.push(el);
        continue;
      }
      if (!c || c.a < 0.1 || luminance(c) <= 0.8 || teinte(c) > 0.12) continue;
      if (!opaque(c)) {
        // Voile clair translucide (`bg-panel2/50`) : sur un fond assombri, il donnait un gris
        // moyen sous un texte clair. Il devient un voile sombre de meme transparence.
        ecritures.push([el, FOND, "voile"]);
        continue;
      }
      const r = el.getBoundingClientRect();
      const grand = r.width >= innerWidth * 0.6 && r.width * Math.max(r.height, el.scrollHeight) >= vue * 0.5;
      ecritures.push([el, FOND, grand ? "page" : "carte"]);
    }
    // Ecriture.
    for (const [el, m, v] of ecritures) el.setAttribute(m, v);
    // Lecture : le texte, jugé sur le fond final.
    const memo = new Map();
    const textes = [];
    for (const el of icones) if (luminance(fondSous(el.parentElement || el, memo)) < 0.35) textes.push([el, "icone"]);
    for (const el of melanges) if (luminance(fondSous(el.parentElement || el, memo)) < 0.35) textes.push([el, "melange"]);
    for (const el of elements) {
      // Une icone SVG (`stroke="currentColor"`) suit la couleur du texte : meme regle.
      if (!aDuTexte(el) && el.tagName.toLowerCase() !== "svg") continue;
      const t = couleur(getComputedStyle(el).color);
      if (!t) continue;
      const fond = luminance(fondSous(el, memo));
      const lt = luminance(t);
      if (fond < 0.35 && lt < 0.45) textes.push([el, teinte(t) < 0.3 ? "clair" : "teinte", t]);
      else if (fond > 0.6 && lt > 0.6) textes.push([el, "sombre", t]);
    }
    // Ecriture. Un texte colore (rouge d'une pastille « critical »…) garde sa teinte, eclaircie.
    for (const [el, sorte, t] of textes) {
      if (sorte === "icone") {
        el.setAttribute(ICONE, "1");
        continue;
      }
      if (sorte === "melange") {
        el.setAttribute(MELANGE, "1");
        continue;
      }
      if (sorte === "teinte") {
        const m = (v) => Math.round(v + (255 - v) * 0.55);
        el.style.setProperty(TEINTE, "rgb(" + m(t.r) + ", " + m(t.g) + ", " + m(t.b) + ")");
      }
      el.setAttribute(TEXTE, sorte);
    }
  }

  // Allume ou coupe Nuit douce selon le fond visible.
  function ajuster() {
    const l = fondVisible();
    const clair = l >= 0.35;
    if (clair === actif) return;
    actif = clair;
    feuilles().forEach((s) => (s.disabled = !clair));
    if (clair) traiter(document.body);
    else {
      retirerMarques(document.documentElement);
      console.log("nuit-douce : page deja sombre, feuille coupee (luminance", l.toFixed(2) + ")");
    }
  }

  actif = fondVisible() >= 0.35;
  if (!actif) {
    feuilles().forEach((s) => (s.disabled = true));
    console.log("nuit-douce : page deja sombre, feuille coupee");
  } else {
    traiter(document.body);
  }

  // Changements de la page, par lots.
  let enAttente = new Set();
  let racineChangee = false;
  let minuterie = 0;
  new MutationObserver((mutations) => {
    for (const m of mutations) {
      if (m.type === "attributes") {
        // Fin (ou debut) du choix d'un element : le lot mis de cote repart au prochain passage.
        if (m.attributeName === "data-trame-choix") continue;
        if (m.target === document.documentElement || m.target === document.body) racineChangee = true;
        else enAttente.add(m.target);
      } else for (const n of m.addedNodes) if (n.nodeType === 1) enAttente.add(n);
    }
    if ((enAttente.size || racineChangee) && !minuterie) {
      minuterie = setTimeout(() => {
        minuterie = 0;
        const lot = [...enAttente].filter((n) => n.isConnected);
        enAttente = new Set();
        if (racineChangee) {
          racineChangee = false;
          // Le site a peut-etre change de theme : on re-mesure. Toute la page n'est reprise que si
          // elle bascule vraiment (sombre -> claire, dans `ajuster`). Avant, chaque changement de
          // classe de html/body retraitait TOUTE la page : Amazon en fait au survol, et la page
          // (et le selecteur du zappeur) ne repondait plus (2026-12-07).
          ajuster();
          if (!actif) return;
        }
        if (!actif) return;
        // Pendant le choix d'un element (zappeur), rien : on reprendra le lot a la fin du choix.
        if (document.documentElement.hasAttribute("data-trame-choix")) {
          lot.forEach((n) => enAttente.add(n));
          return;
        }
        // Un parent et son enfant dans le meme lot : le parent suffit.
        lot.filter((n) => !lot.some((p) => p !== n && p.contains(n))).forEach((n) => traiter(n));
      }, 200);
    }
  }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "data-trame-choix"] });

  // Une application qui dessine son fond apres coup : on re-mesure une fois chargee.
  const remesurer = () => setTimeout(ajuster, 800);
  if (document.readyState === "complete") remesurer();
  else addEventListener("load", remesurer, { once: true });
})();
