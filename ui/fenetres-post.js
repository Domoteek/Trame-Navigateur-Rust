/**
 * Formulaires POST qui demandent une fenetre : Trame doit savoir que c'en est un.
 *
 * Injecte dans TOUS les cadres (le champ de carte d'une page de paiement est souvent le cadre
 * d'un autre site). Quand un formulaire `method="post"` vise une cible nommee ou `_blank`, son
 * adresse recoit pour l'envoi un fragment-temoin (le serveur ne le voit jamais) :
 *   - `#trame-fenetre-post`        : envoye par script, sans geste de Clement ;
 *   - `#trame-fenetre-post-geste`  : envoye juste apres un clic ou une touche.
 * Si la cible existe (un `<iframe>` de la page), rien ne change : le cadre recoit la page.
 * Si elle n'existe pas, le moteur demande une fenetre, et l'hote lit le temoin
 * (`app.rs`, `with_new_window_req_handler`) : la fenetre est ACCORDEE, avec ou sans geste, donc
 * avec ses donnees. Mesure du 2026-12-02 sur Chrome 158 (fenetre visible et `--headless=new`,
 * `outils/mesurer-chrome-3ds.mjs`) : Chrome envoie le POST dans les deux cas, son bloqueur de
 * fenetres ne visant pas les formulaires. Le geste ne sert donc qu'au journal.
 * Avant, l'hote ouvrait l'adresse dans l'onglet d'origine, donc SANS les donnees (un GET) :
 * paiement Cofidis en 4 fois du 2026-12-02, le « 3-D Secure Method » de la banque
 * (`.../methodUrl/threedsmethod/…`) a remplace la page de paiement par une erreur JSON.
 * Banc : `outils/eprouver-3ds-method.mjs`.
 */
(() => {
  if (window.__trame_fenetres_post) return;
  window.__trame_fenetres_post = true;

  const TEMOIN = "trame-fenetre-post";
  const SPECIALES = ["", "_self", "_parent", "_top"];

  // Methode, cible et adresse reelles de l'envoi (le bouton peut les remplacer :
  // `formmethod`, `formtarget`, `formaction`).
  const envoi = (form, bouton) => {
    const attr = (nom, nomBouton) =>
      bouton && bouton.hasAttribute && bouton.hasAttribute(nomBouton) ? bouton.getAttribute(nomBouton) : form.getAttribute(nom);
    const methode = String(attr("method", "formmethod") || "get").toLowerCase();
    const cible = String(attr("target", "formtarget") || "").trim().toLowerCase();
    const parBouton = !!(bouton && bouton.hasAttribute && bouton.hasAttribute("formaction"));
    return { methode, cible, porteur: parBouton ? bouton : form, attribut: parBouton ? "formaction" : "action" };
  };

  // Pose le temoin le temps de l'envoi, puis remet l'adresse d'origine.
  const marquer = (form, bouton) => {
    try {
      const e = envoi(form, bouton);
      if (e.methode !== "post" || SPECIALES.includes(e.cible)) return null;
      const avant = e.porteur.getAttribute(e.attribut);
      const adresse = new URL(avant || location.href, document.baseURI);
      if (!/^https?:$/.test(adresse.protocol) || adresse.hash) return null;
      const geste = !!(navigator.userActivation && navigator.userActivation.isActive);
      adresse.hash = geste ? `${TEMOIN}-geste` : TEMOIN;
      e.porteur.setAttribute(e.attribut, adresse.href);
      return () => {
        if (avant === null) e.porteur.removeAttribute(e.attribut);
        else e.porteur.setAttribute(e.attribut, avant);
      };
    } catch (err) {
      return null;
    }
  };

  // `form.submit()` : pas d'evenement `submit`, l'adresse est lue tout de suite.
  const submitOrigine = HTMLFormElement.prototype.submit;
  HTMLFormElement.prototype.submit = function () {
    const remettre = marquer(this, null);
    try {
      return submitOrigine.call(this);
    } finally {
      if (remettre) remettre();
    }
  };

  // Envoi par un bouton ou `requestSubmit()` : l'adresse est lue juste apres l'evenement.
  window.addEventListener(
    "submit",
    (ev) => {
      const remettre = marquer(ev.target, ev.submitter || null);
      if (remettre) setTimeout(remettre, 0);
    },
    true
  );
})();
