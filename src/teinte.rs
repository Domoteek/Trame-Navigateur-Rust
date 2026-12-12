//! La teinte de Trame vue du cote Rust : pour ce qui ne lit pas les variables CSS de la
//! coquille — les scripts poses DANS les pages (popup de mise a jour, barre du coup d'oeil,
//! recherche dans la page, selecteur de Zap) et la couleur de fond des webviews.
//!
//! Une seule source : `ui/teintes.js`, embarque a la compilation et relu ici. Ecrire une seconde
//! table en Rust, c'etait s'assurer qu'un jour les deux divergent — ce qui etait deja arrive
//! entre la coquille et les pastilles des reglages (2026-11-23).

const TEINTES_JS: &str = include_str!("../ui/teintes.js");

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub fond: String,
    pub surface: String,
    pub surface2: String,
    pub accent: String,
    /// Texte principal et texte secondaire : ceux de « Défaut » pour toutes les teintes.
    pub texte: String,
    pub texte2: String,
}

/// Une valeur `cle: "#xxxxxx"` dans le bloc de la teinte `id` de `teintes.js`.
fn lire(id: &str, cle: &str) -> Option<String> {
    let debut = TEINTES_JS.find(&format!("\n    {id}: {{"))?;
    let bloc = &TEINTES_JS[debut..];
    let bloc = &bloc[..bloc.find("\n    },")?];
    let motif = format!("{cle}: \"");
    let i = bloc.find(&motif)? + motif.len();
    let valeur = &bloc[i..i + bloc[i..].find('"')?];
    rgb(valeur).map(|_| valeur.to_string())
}

/// Teinte dynamique : part de la couleur du site mêlée à chaque fond d'origine. Assez pour que
/// la barre et le rail prennent la couleur du site, assez peu pour que le texte clair reste
/// lisible (choix de Clément le 2026-12-02 : « le 2 »). Même table que `VOILE` de
/// `ui/teintes.js` (vérifié par `voile_identique_a_teintes_js`).
pub const VOILE: [(&str, f64); 5] = [("fond", 0.10), ("fond2", 0.11), ("surface", 0.13), ("surface2", 0.15), ("surface3", 0.17)];

fn voile(cle: &str) -> f64 {
    VOILE.iter().find(|(c, _)| *c == cle).map(|(_, t)| *t).unwrap_or(0.0)
}

/// `a` mêlé à `b` dans la proportion `t` (0 = a, 1 = b), en hexadécimal.
fn melanger(a: (u8, u8, u8), b: (u8, u8, u8), t: f64) -> String {
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    hex((m(a.0, b.0), m(a.1, b.1), m(a.2, b.2)))
}

fn hex((r, g, b): (u8, u8, u8)) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// La palette de la teinte `id` ; « dynamique » prend la couleur du site (rendue lisible) pour
/// l'accent, et en voile les fonds d'origine.
pub fn palette(id: &str, site: Option<&str>) -> Palette {
    let base = |cle: &str| lire(id, cle).or_else(|| lire("defaut", cle)).unwrap_or_else(|| "#60a5fa".into());
    let mut p = Palette {
        fond: base("fond"),
        surface: base("surface"),
        surface2: base("surface2"),
        accent: base("accent"),
        texte: base("texte"),
        texte2: base("texte2"),
    };
    if id == "dynamique" {
        if let Some(a) = site.and_then(lisible) {
            let c = rgb(&a).unwrap_or((96, 165, 250));
            let teinter = |v: &str, cle: &str| melanger(rgb(v).unwrap_or((8, 11, 17)), c, voile(cle));
            p.fond = teinter(&p.fond, "fond");
            p.surface = teinter(&p.surface, "surface");
            p.surface2 = teinter(&p.surface2, "surface2");
            p.accent = a;
        }
    }
    p
}

/// Couleur dominante d'une icône PNG (celle que WebView2 donne par GetFavicon) : la teinte la
/// plus présente parmi les pixels opaques et colorés, pondérée par leur vivacité. None si
/// l'icône est grise, noire ou blanche (Wikipédia, GitHub) : la teinte d'origine reste alors.
/// Sert quand le site n'annonce pas de `theme-color` (YouTube rouge, Amazon orange).
pub fn couleur_dominante(png: &[u8]) -> Option<String> {
    let mut decodeur = png::Decoder::new(std::io::Cursor::new(png));
    decodeur.set_transformations(png::Transformations::normalize_to_color8());
    let mut lecteur = decodeur.read_info().ok()?;
    let mut tampon = vec![0u8; lecteur.output_buffer_size()];
    let info = lecteur.next_frame(&mut tampon).ok()?;
    let donnees = &tampon[..info.buffer_size()];
    let pas = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None, // niveaux de gris : pas de teinte
    };
    // 24 secteurs de teinte : poids, somme des composantes pondérées.
    let mut secteurs = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 24];
    let (mut opaques, mut colores) = (0u32, 0u32);
    for px in donnees.chunks_exact(pas) {
        if pas == 4 && px[3] < 128 {
            continue;
        }
        opaques += 1;
        let (r, g, b) = (px[0], px[1], px[2]);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let chroma = (max - min) as f64;
        if chroma < 48.0 || max < 48 {
            continue;
        }
        colores += 1;
        let (rf, gf, bf) = (r as f64, g as f64, b as f64);
        let mut teinte = if max == r {
            60.0 * ((gf - bf) / chroma)
        } else if max == g {
            60.0 * ((bf - rf) / chroma + 2.0)
        } else {
            60.0 * ((rf - gf) / chroma + 4.0)
        };
        if teinte < 0.0 {
            teinte += 360.0;
        }
        let s = &mut secteurs[((teinte / 15.0) as usize).min(23)];
        s.0 += chroma;
        s.1 += rf * chroma;
        s.2 += gf * chroma;
        s.3 += bf * chroma;
    }
    // Trop peu de couleur (un logo noir avec un liseré) : on ne devine pas.
    if colores < 4 || (colores as f64) < opaques as f64 * 0.08 {
        return None;
    }
    // Le meilleur secteur avec ses deux voisins (une teinte déborde souvent sur le suivant).
    let somme = |i: usize| {
        let (a, b, c) = (secteurs[(i + 23) % 24], secteurs[i], secteurs[(i + 1) % 24]);
        (a.0 + b.0 + c.0, a.1 + b.1 + c.1, a.2 + b.2 + c.2, a.3 + b.3 + c.3)
    };
    let meilleur = (0..24).map(somme).max_by(|x, y| x.0.total_cmp(&y.0))?;
    if meilleur.0 <= 0.0 {
        return None;
    }
    let c = |v: f64| (v / meilleur.0).round().clamp(0.0, 255.0) as u8;
    Some(hex((c(meilleur.1), c(meilleur.2), c(meilleur.3))))
}

/// Luminance relative (WCAG) d'une couleur.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let l = |c: u8| {
        let s = c as f64 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * l(r) + 0.7152 * l(g) + 0.0722 * l(b)
}

/// La couleur d'un site rendue lisible sur les surfaces sombres : eclaircie (melee de blanc)
/// jusqu'a un contraste de 3:1 sur le fond. GitHub annonce un gris presque noir : pris tel
/// quel, la selection de l'adresse disparaissait (2026-12-01). Meme regle que `lisible` de
/// `ui/teintes.js`. Un gris (ecart entre composantes < 24) n'a pas de teinte a preter : None,
/// l'accent d'origine reste (un gris eclairci donnait une selection terne).
pub fn lisible(couleur: &str) -> Option<String> {
    let (r, g, b) = rgb(couleur)?;
    if r.max(g).max(b) - r.min(g).min(b) < 24 {
        return None;
    }
    let fond = luminance((8, 11, 17)) + 0.05;
    for pas in 0..=20u32 {
        let t = pas as f64 / 20.0;
        let m = |c: u8| (c as f64 + (255.0 - c as f64) * t).round() as u8;
        let v = (m(r), m(g), m(b));
        if (luminance(v) + 0.05) / fond >= 3.0 {
            return Some(hex(v));
        }
    }
    Some("#ffffff".into())
}

/// `#abc`, `#aabbcc`, `rgb(r, g, b)` ou `rgba(r, g, b, a)` en (r, g, b). YouTube annonce
/// `rgba(255, 255, 255, 0.98)` : en hexadécimal seulement, sa couleur était perdue.
pub fn rgb(couleur: &str) -> Option<(u8, u8, u8)> {
    let c = couleur.trim();
    if let Some(corps) = c.strip_prefix("rgba(").or_else(|| c.strip_prefix("rgb(")) {
        let v: Vec<u8> = corps
            .strip_suffix(')')?
            .split(|x: char| x == ',' || x == ' ' || x == '/')
            .filter(|x| !x.is_empty())
            .take(3)
            .map(|x| x.parse::<u8>().ok())
            .collect::<Option<_>>()?;
        return (v.len() == 3).then(|| (v[0], v[1], v[2]));
    }
    let h = c.strip_prefix('#')?;
    let h: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((v(0)?, v(2)?, v(4)?))
}

/// La couleur de fond d'une webview avant qu'elle ne peigne : celle de la teinte.
pub fn couleur_fond(p: &Palette) -> (u8, u8, u8, u8) {
    let (r, g, b) = rgb(&p.fond).unwrap_or((8, 11, 17));
    (r, g, b, 255)
}

/// L'objet JS que recoivent les scripts poses dans les pages, a la place de `__TRAME_TEINTE__`.
pub fn js(p: &Palette) -> String {
    let (r, g, b) = rgb(&p.accent).unwrap_or((96, 165, 250));
    // Un accent eclairci pour le texte sur fond sombre : 40 % d'accent, 60 % de blanc.
    let m = |c: u8| ((c as u16 * 2 + 255 * 3) / 5) as u8;
    format!(
        "{{\"fond\":\"{}\",\"surface\":\"{}\",\"surface2\":\"{}\",\"accent\":\"{}\",\"rgb\":\"{r}, {g}, {b}\",\"clair\":\"#{:02x}{:02x}{:02x}\",\"texte\":\"{}\",\"texte2\":\"{}\"}}",
        p.fond, p.surface, p.surface2, p.accent, m(r), m(g), m(b), p.texte, p.texte2
    )
}

/// Pose la palette dans un script : `__TRAME_TEINTE__` devient l'objet de couleurs.
pub fn injecter(script: &str, p: &Palette) -> String {
    script.replace("__TRAME_TEINTE__", &js(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ui/palette.css` et la teinte « defaut » de `ui/teintes.js` disent la même chose : sans
    /// cela, choisir « Défaut » ne rendrait pas l'aspect d'origine, et les scripts posés dans les
    /// sites n'auraient pas les couleurs de la coquille.
    #[test]
    fn palette_css_et_teinte_defaut_concordent() {
        const PALETTE_CSS: &str = include_str!("../ui/palette.css");
        let css = |var: &str| -> String {
            let motif = format!("{var}: ");
            let i = PALETTE_CSS.find(&motif).unwrap_or_else(|| panic!("{var} absent de palette.css")) + motif.len();
            PALETTE_CSS[i..i + PALETTE_CSS[i..].find(';').unwrap()].trim().to_string()
        };
        for (var, cle) in [
            ("--fond", "fond"), ("--fond-2", "fond2"), ("--surface", "surface"), ("--surface-2", "surface2"),
            ("--surface-3", "surface3"), ("--accent", "accent"), ("--accent-2", "accent2"),
            ("--texte", "texte"), ("--texte-2", "texte2"), ("--texte-3", "texte3"),
        ] {
            assert_eq!(Some(css(var)), lire("defaut", cle), "{var} (palette.css) ≠ defaut.{cle} (teintes.js)");
        }
    }

    #[test]
    fn les_scripts_des_pages_recoivent_les_couleurs_de_texte() {
        for id in ["defaut", "violet", "dynamique"] {
            let js = js(&palette(id, Some("#e11d48")));
            assert!(js.contains("\"texte\":\"#e9eefa\""), "{id} : {js}");
            assert!(js.contains("\"texte2\":\"#97a4bb\""), "{id} : {js}");
        }
    }

    #[test]
    fn la_table_js_est_lue_pour_chaque_teinte() {
        for id in ["defaut", "menthe", "ciel", "violet", "ambre", "ardoise"] {
            assert!(lire(id, "fond").is_some(), "{id} : fond");
            assert!(lire(id, "surface2").is_some(), "{id} : surface2");
            assert!(lire(id, "accent").is_some(), "{id} : accent");
        }
        assert_eq!(palette("ambre", None).accent, "#fbbf24");
        assert_eq!(palette("defaut", None).fond, "#080b11");
        assert_ne!(palette("ciel", None), palette("defaut", None), "Ciel n'est plus Défaut");
    }

    #[test]
    fn dynamique_prend_l_accent_du_site_et_voile_les_fonds() {
        let p = palette("dynamique", Some("#e11d48"));
        let d = palette("defaut", None);
        assert_eq!(p.accent, "#e11d48");
        // 10 % de rouge dans le fond, 13 % dans la surface : plus rouge, toujours sombre.
        assert_eq!(p.fond, melanger((8, 11, 17), (0xe1, 0x1d, 0x48), 0.10));
        let (r, g, b) = rgb(&p.surface).unwrap();
        let (r0, _, _) = rgb(&d.surface).unwrap();
        assert!(r > r0 && luminance((r, g, b)) < 0.03, "{}", p.surface);
        // Un gris ou rien : la palette d'origine, fonds compris.
        assert_eq!(palette("dynamique", Some("rgb(1,2,3)")), palette("dynamique", None));
        assert_eq!(palette("dynamique", Some("#1e2327")).fond, d.fond);
        assert_eq!(palette("inconnue", None), d);
        // rgb()/rgba() se lisent aussi (YouTube annonce `rgba(255, 255, 255, 0.98)`).
        assert_eq!(rgb("rgba(255, 255, 255, 0.98)"), Some((255, 255, 255)));
        assert_eq!(lisible("rgb(225, 29, 72)").as_deref(), Some("#e11d48"));
    }

    /// Le voile de la coquille (`ui/teintes.js`) et celui des scripts posés dans les pages
    /// (ici) sont la même table : sinon la barre et le popup d'une page n'auraient pas la même
    /// couleur.
    #[test]
    fn voile_identique_a_teintes_js() {
        let debut = TEINTES_JS.find("const VOILE = {").expect("VOILE absent de teintes.js");
        let bloc = &TEINTES_JS[debut..debut + TEINTES_JS[debut..].find('}').unwrap()];
        for (cle, t) in VOILE {
            let motif = format!("{cle}: ");
            let i = bloc.find(&motif).unwrap_or_else(|| panic!("{cle} absent du VOILE de teintes.js")) + motif.len();
            let v: f64 = bloc[i..].split(|c: char| c == ',' || c.is_whitespace()).next().unwrap().parse().unwrap();
            assert_eq!(v, t, "{cle}");
        }
    }

    /// Une icône PNG de `cote` px : `peindre(x, y)` donne chaque pixel RGBA.
    fn icone(cote: u32, peindre: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut sortie = Vec::new();
        {
            let mut e = png::Encoder::new(&mut sortie, cote, cote);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            let px: Vec<u8> = (0..cote * cote).flat_map(|i| peindre(i % cote, i / cote)).collect();
            w.write_image_data(&px).unwrap();
        }
        sortie
    }

    #[test]
    fn la_couleur_dominante_d_une_icone() {
        // Le triangle blanc sur rouge de YouTube : rouge.
        let yt = icone(32, |x, y| if (10..22).contains(&x) && (12..20).contains(&y) { [255, 255, 255, 255] } else { [255, 0, 0, 255] });
        assert_eq!(couleur_dominante(&yt).as_deref(), Some("#ff0000"));
        // Orange sur fond transparent : le transparent ne compte pas.
        let orange = icone(16, |x, _| if x < 8 { [255, 153, 0, 255] } else { [0, 0, 0, 0] });
        assert_eq!(couleur_dominante(&orange).as_deref(), Some("#ff9900"));
        // Gris, noir et blanc (GitHub, Wikipédia) : rien.
        let gris = icone(16, |x, _| if x < 8 { [20, 20, 20, 255] } else { [240, 240, 240, 255] });
        assert_eq!(couleur_dominante(&gris), None);
        // Un liseré de couleur sur un logo noir : trop peu pour deviner.
        let lisere = icone(32, |x, y| if x == 0 && y < 2 { [0, 0, 255, 255] } else { [0, 0, 0, 255] });
        assert_eq!(couleur_dominante(&lisere), None);
        // Pas une image : rien, sans panique.
        assert_eq!(couleur_dominante(b"pas un png"), None);
    }

    #[test]
    fn un_site_trop_sombre_est_eclairci() {
        // theme-color de GitHub : un gris presque noir, la selection etait invisible -> accent d'origine.
        assert_eq!(palette("dynamique", Some("#1e2327")).accent, palette("defaut", None).accent);
        // Un bleu nuit garde sa teinte, eclairci jusqu'a 3:1.
        let a = palette("dynamique", Some("#0a1a40")).accent;
        assert_ne!(a, "#0a1a40");
        assert!((luminance(rgb(&a).unwrap()) + 0.05) / (luminance((8, 11, 17)) + 0.05) >= 3.0, "{a}");
        // Une couleur deja lisible ne bouge pas.
        assert_eq!(lisible("#60a5fa").as_deref(), Some("#60a5fa"));
        assert_eq!(lisible("#e11d48").as_deref(), Some("#e11d48"));
    }

    #[test]
    fn l_objet_js_et_le_fond() {
        let p = palette("menthe", None);
        let js = js(&p);
        assert!(js.contains("\"rgb\":\"52, 211, 153\""), "{js}");
        assert!(js.contains("\"accent\":\"#34d399\""));
        assert_eq!(couleur_fond(&p), (7, 16, 14, 255));
        assert_eq!(injecter("var T = __TRAME_TEINTE__;", &p), format!("var T = {js};"));
    }
}
