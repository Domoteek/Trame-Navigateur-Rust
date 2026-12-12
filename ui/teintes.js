/* Teintes de la coquille — UNE table, lue par la coquille (chrome.js) et par les réglages.
 *
 * Pourquoi ici : la table vivait dans chrome.js et les réglages dessinaient leurs pastilles
 * avec d'autres couleurs, écrites à la main. « Ciel » y était même identique à « Défaut ».
 * Constat de Clément le 2026-11-23 : « les modifications sont minimes ». Une teinte change
 * désormais les fonds ET les surfaces ET l'accent, et chaque bleu de chrome.css passe par
 * `--accent-rgb` au lieu d'être écrit en dur.
 *
 * `defaut` reprend exactement les valeurs de `ui/palette.css` (vérifié par `teinte::tests`) :
 * choisir « Défaut » retire les variables posées, et l'aspect d'origine revient tel quel. Ses
 * trois gris de texte servent aussi aux scripts posés dans les sites (`src/teinte.rs`), qui ne
 * voient pas les variables CSS de Trame ; les autres teintes gardent ces gris.
 */
(function () {
  const TEINTES = {
    defaut: {
      nom: "Défaut",
      fond: "#080b11", fond2: "#0b0f17", surface: "#101521", surface2: "#151c2a", surface3: "#1b2434",
      accent: "#60a5fa", accent2: "#a78bfa",
      texte: "#e9eefa", texte2: "#97a4bb", texte3: "#8390a6",
    },
    menthe: {
      nom: "Menthe",
      fond: "#07100e", fond2: "#0a1513", surface: "#0d1a18", surface2: "#122321", surface3: "#182d2a",
      accent: "#34d399", accent2: "#6ee7b7",
    },
    ciel: {
      nom: "Ciel",
      fond: "#060d14", fond2: "#09121b", surface: "#0c1824", surface2: "#112131", surface3: "#162a3d",
      accent: "#38bdf8", accent2: "#7dd3fc",
    },
    violet: {
      nom: "Violet",
      fond: "#0c0914", fond2: "#110c1b", surface: "#161027", surface2: "#1e1633", surface3: "#261d40",
      accent: "#a78bfa", accent2: "#f0abfc",
    },
    ambre: {
      nom: "Ambre",
      fond: "#0f0b05", fond2: "#141008", surface: "#1a1408", surface2: "#241c0d", surface3: "#2e2412",
      accent: "#fbbf24", accent2: "#fde68a",
    },
    ardoise: {
      nom: "Ardoise",
      fond: "#0b0c0f", fond2: "#0f1115", surface: "#14181f", surface2: "#1b2029", surface3: "#232934",
      accent: "#94a3b8", accent2: "#cbd5e1",
    },
  };
  // « Dynamique » : la couleur du site affiché (`<meta name="theme-color">`, sinon la couleur
  // dominante de son icône) pour l'accent, et en VOILE sur les fonds d'origine : une petite
  // part seulement, pour que la barre et le rail prennent la couleur du site sans que le texte
  // clair perde sa lisibilité (choix de Clément le 2026-12-02 : « le 2 »). Même table que
  // `VOILE` de src/teinte.rs (vérifié par `teinte::tests::voile_identique_a_teintes_js`).
  const DYNAMIQUE = { nom: "Dynamique" };
  const VOILE = { fond: 0.10, fond2: 0.11, surface: 0.13, surface2: 0.15, surface3: 0.17 };

  /** `a` mêlé à `b` (« r, g, b ») dans la proportion `t`, en hexadécimal. */
  function melanger(a, b, t) {
    const x = a.split(", ").map(Number);
    const y = b.split(", ").map(Number);
    return "#" + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join("");
  }

  /** « r, g, b » d'une couleur CSS quelconque (#abc, #aabbcc, rgb(), hsl()…), ou null.
   *
   *  Vitesse (mesuree sur le vrai binaire, 2026-11-23) : passer par le navigateur (element
   *  temporaire + getComputedStyle) coutait 1,7 ms a chaque changement d'onglet en mode
   *  dynamique, car il force un recalcul de style. Hexadecimal et rgb()/rgba() se lisent donc
   *  directement, et chaque reponse est gardee : un site annonce toujours la meme couleur. */
  const memo = new Map();
  function rgb(couleur) {
    if (!couleur) return null;
    const c = couleur.trim();
    if (memo.has(c)) return memo.get(c);
    let r = null;
    const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})([0-9a-f]{2})?$/i.exec(c);
    const fn = !hex && /^rgba?\(\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})\s*(?:[,/][^)]*)?\)$/i.exec(c);
    if (hex) {
      let h = hex[1];
      if (h.length === 3) h = h.split("").map((x) => x + x).join("");
      r = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)).join(", ");
    } else if (fn) {
      const v = [fn[1], fn[2], fn[3]].map(Number);
      if (v.every((x) => x <= 255)) r = v.join(", ");
    } else {
      // Le reste (hsl(), noms de couleur) : le navigateur sait le lire.
      const sonde = document.createElement("span");
      sonde.style.color = c;
      if (sonde.style.color) {
        sonde.style.display = "none";
        document.documentElement.appendChild(sonde);
        const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(getComputedStyle(sonde).color);
        sonde.remove();
        if (m) r = `${m[1]}, ${m[2]}, ${m[3]}`;
      }
    }
    if (memo.size > 64) memo.clear();
    memo.set(c, r);
    return r;
  }

  const VARIABLES = [
    ["--fond", "fond"], ["--fond-2", "fond2"], ["--surface", "surface"],
    ["--surface-2", "surface2"], ["--surface-3", "surface3"],
    ["--accent", "accent"], ["--accent-2", "accent2"],
  ];

  /** Luminance relative (WCAG) de « r, g, b ». */
  function luminance(v) {
    const [r, g, b] = v.map((c) => {
      const s = c / 255;
      return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }

  /** La couleur d'un site rendue lisible sur les surfaces sombres de Trame : éclaircie (mêlée de
   *  blanc) jusqu'à un contraste de 3:1 sur le fond. GitHub annonce un gris presque noir : pris
   *  tel quel, la sélection de l'adresse et les accents disparaissaient (2026-12-01). Même règle
   *  que `teinte::lisible` côté Rust. Un gris (écart entre composantes < 24) n'a pas de teinte à
   *  prêter : null, l'accent d'origine reste (un gris éclairci donnait une sélection terne). */
  function lisible(couleur) {
    const r = rgb(couleur);
    if (!r) return null;
    const v = r.split(", ").map(Number);
    if (Math.max(...v) - Math.min(...v) < 24) return null;
    const fond = luminance([8, 11, 17]) + 0.05;
    for (let pas = 0; pas <= 20; pas++) {
      const t = pas / 20;
      const m = v.map((c) => Math.round(c + (255 - c) * t));
      if ((luminance(m) + 0.05) / fond >= 3.0) {
        return pas === 0 ? couleur : "#" + m.map((c) => c.toString(16).padStart(2, "0")).join("");
      }
    }
    return "#ffffff";
  }

  /** Pose la teinte `id` sur la page (variables CSS de :root). `site` sert au mode dynamique. */
  function appliquer(id, site) {
    const racine = document.documentElement.style;
    let t = null;
    if (id === "dynamique") {
      const a = lisible(site);
      if (a) {
        t = { accent: a, accent2: a };
        const c = rgb(a);
        for (const [cle, part] of Object.entries(VOILE)) t[cle] = melanger(rgb(TEINTES.defaut[cle]), c, part);
      }
    } else if (id && id !== "defaut" && TEINTES[id]) {
      t = TEINTES[id];
    }
    for (const [variable, cle] of VARIABLES) {
      if (t && t[cle]) racine.setProperty(variable, t[cle]);
      else racine.removeProperty(variable);
    }
    const a = t && rgb(t.accent);
    const b = t && rgb(t.accent2);
    if (a) racine.setProperty("--accent-rgb", a); else racine.removeProperty("--accent-rgb");
    if (b) racine.setProperty("--accent-2-rgb", b); else racine.removeProperty("--accent-2-rgb");
    document.documentElement.dataset.teinte = id || "defaut";
  }

  /** Suit l'etat pousse par l'hote (`theme`, `teinteSite`) : ne repose que si la teinte change,
   *  l'etat arrivant plusieurs fois par seconde. Pour les pages internes (Nouvel onglet,
   *  telechargements, coup d'oeil, Zap) : une ligne dans leur `etat(s)`. */
  let posee = null;
  function suivre(s) {
    const id = (s && s.theme) || "defaut";
    const site = id === "dynamique" ? (s && s.teinteSite) || "" : "";
    const cle = id + "|" + site;
    if (cle === posee) return;
    posee = cle;
    appliquer(id, site);
  }

  window.TrameTeintes = { TEINTES, DYNAMIQUE, appliquer, suivre, rgb };
})();
