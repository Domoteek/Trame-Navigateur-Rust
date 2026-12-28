// Releve des images d'une page (voir src/app/images.rs). Evalue par Trame dans l'onglet affiche,
// quelques secondes apres un chargement ; rend une chaine JSON. Ne modifie pas la page.
// Les icones de Gmail sont surtout des FONDS CSS, absents de `document.images` : on les redemande
// par `new Image()` (celles deja recues sortent de la memoire du moteur, sans reseau).
(async () => {
  const OBSERVATION_MS = 5000;
  const MAX_ELEMENTS = 6000;
  const MAX_FONDS = 60;
  const debut = performance.now();
  const reseau = (u) => /^https?:/i.test(u || "");
  const site = (u) => { try { return new URL(u, location.href).hostname; } catch (e) { return "?"; } };
  const compter = (adresses) => {
    const n = {};
    for (const a of adresses) n[site(a)] = (n[site(a)] || 0) + 1;
    return Object.entries(n).sort((a, b) => b[1] - a[1]).slice(0, 6).map(([s, k]) => s + "×" + k).join(" ");
  };
  // Un pixel de suivi n'est pas une image qui manque.
  const pixel = (i) => [i.getAttribute("width"), i.getAttribute("height")].some((v) => v !== null && /^[0-2](px)?$/.test(v));

  // adresse -> "ok" | "attente" | "cassee"
  const lireImages = () => {
    const etats = new Map();
    for (const i of document.images) {
      const a = i.currentSrc || i.src;
      if (!reseau(a) || pixel(i) || !i.getClientRects().length) continue;
      if (!i.complete && i.loading === "lazy") continue;
      etats.set(a, !i.complete ? "attente" : i.naturalWidth === 0 ? "cassee" : "ok");
    }
    return etats;
  };

  const fonds = new Map();
  let vus = 0;
  for (const el of document.querySelectorAll("body *")) {
    if (++vus > MAX_ELEMENTS || fonds.size >= MAX_FONDS) break;
    const s = getComputedStyle(el);
    const valeur = s.backgroundImage + " " + (s.maskImage || s.webkitMaskImage || "");
    if (!valeur.includes("url(")) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 8 || r.height < 8) continue;
    for (const m of valeur.matchAll(/url\("([^"]+)"\)/g)) if (reseau(m[1])) fonds.set(m[1], "attente");
  }

  const avant = lireImages();
  let progresse = false;
  const sondes = [...fonds.keys()].map((a) => new Promise((fini) => {
    const i = new Image();
    i.onload = () => {
      fonds.set(a, "ok");
      // Arrivee du reseau, pas de la memoire : la page est lente, pas bloquee.
      if (performance.now() - debut > 1500) progresse = true;
      fini();
    };
    i.onerror = () => { fonds.set(a, "cassee"); fini(); };
    i.src = a;
  }));
  const encore = [...avant.values()].includes("attente");
  const delai = new Promise((r) => setTimeout(r, OBSERVATION_MS));
  await (encore ? delai : Promise.race([Promise.all(sondes), delai]));

  const apres = lireImages();
  for (const [a, e] of apres) if (e === "ok" && avant.get(a) === "attente") progresse = true;
  const toutes = new Map([...fonds, ...apres]);
  const de = (etat) => [...toutes].filter(([, e]) => e === etat).map(([a]) => a);
  const attente = de("attente");
  const cassees = de("cassee");

  // Recharger effacerait ce qui est en train d'etre ecrit.
  const visible = (e) => e.getClientRects().length > 0;
  const texte = [...document.querySelectorAll("input, textarea")].some((c) =>
    !/^(hidden|checkbox|radio|button|submit|reset|image)$/.test(c.type) && c.value !== c.defaultValue && visible(c));
  const riche = [...document.querySelectorAll("[contenteditable]")].some((e) =>
    e.isContentEditable && visible(e) && e.textContent.trim() !== "");
  const foyer = document.activeElement;
  const saisie = texte || riche || !!(foyer && (foyer.isContentEditable || foyer.tagName === "IFRAME"));
  const lecture = [...document.querySelectorAll("video, audio")].some((m) => !m.paused && !m.ended && m.currentTime > 0);
  const sw = navigator.serviceWorker && navigator.serviceWorker.controller;

  return JSON.stringify({
    adresse: location.href,
    total: toutes.size,
    attente: attente.length,
    cassees: cassees.length,
    sitesAttente: compter(attente),
    sitesCassees: compter(cassees),
    progresse, saisie, lecture,
    document: document.readyState,
    serviceWorker: sw ? sw.state : "aucun",
  });
})()
