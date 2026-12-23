/**
 * Ajustement à la largeur, injecté dans la page principale de chaque onglet.
 *
 * Demande de Clément du 2026-11-28 (AliExpress coupé à droite, barre de défilement horizontale) :
 * la version « ordinateur » de certains sites a une largeur minimale (~1 200 px) plus grande que
 * la place laissée par le rail. Ce script ne fait que MESURER : la largeur de la page
 * (`scrollWidth`) et celle de la vue (`clientWidth`), au chargement, après les pages qui se
 * construisent tard, et quand la fenêtre change de taille. L'hôte décide du zoom (`app/ajuster.rs`).
 *
 * Embarqué à la compilation (`include_str!`).
 */
(() => {
  if (window.__trame_ajuster || window.top !== window) return;
  window.__trame_ajuster = true;

  let charge = true;
  let minuterie = 0;

  const mesurer = () => {
    const d = document.documentElement;
    if (!d || !document.body) return;
    const vue = d.clientWidth;
    const page = Math.max(d.scrollWidth, document.body.scrollWidth);
    if (!vue || !page) return;
    // Place prise par la barre de défilement : une page en `100vw` la recouvre sans être coupée.
    const barre = Math.max(0, innerWidth - vue);
    try {
      window.ipc.postMessage(
        JSON.stringify({ m: "largeurPage", page, vue, barre, site: location.host, charge })
      );
    } catch (e) {
      /* page sans pont */
    }
    charge = false;
  };
  const plusTard = (ms) => {
    clearTimeout(minuterie);
    minuterie = setTimeout(mesurer, ms);
  };

  addEventListener("load", () => {
    plusTard(300);
    // Les sites qui se construisent après `load` (AliExpress, boutiques en React).
    setTimeout(mesurer, 2000);
    setTimeout(mesurer, 5000);
  });
  addEventListener("resize", () => plusTard(250));
  addEventListener("pageshow", (e) => {
    if (e.persisted) {
      charge = true;
      plusTard(300);
    }
  });
})();
