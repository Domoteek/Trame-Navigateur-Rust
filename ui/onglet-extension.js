// `chrome.tabs.query` dans la fenêtre d'une extension (panneau de droite de Trame).
//
// Dans Chrome, la fenêtre d'action n'est pas un onglet : `query({active: true, currentWindow: true})`
// y rend la page affichée derrière. Pour WebView2, chaque webview est un onglet « actif » seul dans
// sa propre fenêtre : la même demande rend la fenêtre de l'extension ELLE-MÊME. « Get cookies.txt
// LOCALLY » cherchait donc les cookies de `chrome-extension://…` et n'en trouvait aucun (mesure du
// 2026-12-23 ; `chrome.cookies` et `chrome.downloads`, eux, répondent bien).
//
// Ce script rend la réponse de Chrome. L'extension ne reçoit aucune adresse par lui : il envoie à
// Trame les onglets que Chromium lui montre DÉJÀ (donc selon ses permissions), et Trame ne répond
// que par le numéro de celui qui est affiché — rien pour un onglet privé ou d'une autre cloison.
// Sans réponse, la demande suit son cours d'origine.
(() => {
  if (location.protocol !== "chrome-extension:") return;
  const t = globalThis.chrome && chrome.tabs;
  if (!t || typeof t.query !== "function" || t.query.__trame) return;
  const natif = t.query.bind(t);
  const FENETRE_COURANTE = -2; // chrome.windows.WINDOW_ID_CURRENT
  const SURFACE = /^https?:\/\/trame\.localhost\/chrome\.html/; // la barre et le rail

  const lire = (filtre) => new Promise((ok, non) => {
    natif(filtre, (liste) => {
      const e = chrome.runtime.lastError;
      if (e) non(new Error(e.message));
      else ok(liste);
    });
  });
  const soiMeme = () => new Promise((ok) => t.getCurrent((o) => ok(o && o.id)));

  const attentes = new Map();
  let numero = 0;
  Object.defineProperty(window, "__trameOngletActif", {
    value: (n, id) => {
      const suite = attentes.get(n);
      attentes.delete(n);
      if (suite) suite(id);
    },
  });
  const affiche = (onglets) => new Promise((ok) => {
    const n = ++numero;
    attentes.set(n, ok);
    setTimeout(() => window.__trameOngletActif(n, null), 1500);
    window.ipc.postMessage(JSON.stringify({
      m: "ongletActif",
      n,
      onglets: onglets.filter((o) => o.url).map((o) => [o.id, o.url, o.lastAccessed || 0]),
    }));
  });

  const ongletAffiche = async (moi) => affiche((await lire({})).filter((o) => o.id !== moi));

  // Le service worker de l'extension n'a pas de lien avec Trame : il pose la question ici
  // (adaptateur v4, `src/extensions_chrome.rs`).
  chrome.runtime.onMessage.addListener((m, envoyeur, repondre) => {
    if (!m || m.__trame_onglet !== true || envoyeur.id !== chrome.runtime.id || envoyeur.tab) return;
    soiMeme().then(ongletAffiche).then(repondre, () => repondre(null));
    return true;
  });

  const chercher = async (filtre) => {
    const moi = await soiMeme();
    const actif = await ongletAffiche(moi);
    if (actif === null) return lire(filtre);
    const { active, highlighted, ...reste } = filtre;
    // Tous les onglets de Trame sont dans sa seule fenêtre.
    if (reste.currentWindow === true) delete reste.currentWindow;
    if (reste.lastFocusedWindow === true) delete reste.lastFocusedWindow;
    if (reste.windowId === FENETRE_COURANTE) delete reste.windowId;
    return (await lire(reste))
      .filter((o) => o.id !== moi && !SURFACE.test(o.url || ""))
      .map((o) => ({ ...o, active: o.id === actif, highlighted: o.id === actif, selected: o.id === actif }))
      .filter((o) => (typeof active !== "boolean" || o.active === active)
        && (typeof highlighted !== "boolean" || o.highlighted === highlighted));
  };

  const adapte = function (filtre, rappel) {
    const promesse = chercher(Object.assign({}, filtre));
    if (typeof rappel !== "function") return promesse;
    // En cas d'erreur, l'appel d'origine : lui seul sait remplir `chrome.runtime.lastError`.
    promesse.then((l) => rappel(l), () => natif(filtre, rappel));
  };
  adapte.__trame = true;
  try { t.query = adapte; } catch (_) {}
})();
