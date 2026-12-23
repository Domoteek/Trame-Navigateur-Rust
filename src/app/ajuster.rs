//! Ajustement automatique d'une page trop large pour l'onglet.
//!
//! Demande de Clément du 2026-11-28 : AliExpress coupé à droite (barre de défilement horizontale)
//! parce que sa version ordinateur exige ~1 200 px et que le rail n'en laisse que ~1 110. Chrome
//! ferait pareil ; Trame, lui, dézoome la page juste assez pour qu'elle tienne.
//!
//! Le script `ui/ajuster.js` mesure ; ici on décide :
//!  - la page déborde → zoom = place réelle / largeur de la page, au centième près, jamais sous
//!    [`ZOOM_AUTO_MIN`] (en dessous le texte devient trop petit : mieux vaut défiler) ;
//!  - la fenêtre s'élargit → on remonte vers 100 % d'après la largeur retenue ;
//!  - on change de site → retour à 100 % (le nouveau site sera remesuré) ;
//!  - un zoom choisi à la main (Ctrl +, Ctrl -, Ctrl 0) l'emporte : l'onglet n'est plus ajusté
//!    tant qu'il reste sur ce site ;
//!  - une page ÉLASTIQUE (elle s'élargit avec la vue : `100vw` sous une barre de défilement, bandeau
//!    qui dépasse) déborde à tous les zooms : on revient à 100 % et on n'y touche plus sur ce site.
//!    Sans cela, spotify.com descendait de 99 à 67 % cran par cran (journal du 2026-12-23).
//!
//! Le zoom passe par `SetZoomFactor` comme le zoom manuel, jamais par un `zoom` CSS.

use super::*;

/// En dessous de 67 %, un site prévu pour 1 200 px devient illisible : on laisse défiler.
pub(super) const ZOOM_AUTO_MIN: f64 = 0.67;

/// Débordement en dessous duquel on ne touche à rien (arrondis, bordure d'un pixel).
const TOLERANCE_PX: f64 = 4.0;

/// Ajustement en cours sur un onglet.
#[derive(Debug, Clone)]
pub(super) struct Ajustement {
    /// Largeur de la page en px CSS (celle qui débordait).
    pub largeur: f64,
    /// Largeur de la vue en px CSS lors de cette mesure.
    pub vue: f64,
    /// La page suit la largeur de la vue : dézoomer n'y change rien, on la laisse à 100 %.
    pub elastique: bool,
    /// Site mesuré : un autre site repart de 100 %.
    pub site: String,
}

/// Zoom qui fait tenir `page` px CSS dans `place` px CSS mesurés à 100 %.
/// `None` si la page tient déjà, ou s'il faudrait descendre sous [`ZOOM_AUTO_MIN`].
pub(super) fn zoom_ajuste(place: f64, page: f64) -> Option<f64> {
    if !(place.is_finite() && page.is_finite()) || place <= 0.0 || page <= 0.0 {
        return None;
    }
    if page <= place + TOLERANCE_PX {
        return Some(1.0);
    }
    // Au centième inférieur : un rien trop petit vaut mieux qu'un rien trop large.
    let facteur = (place / page * 100.0).floor() / 100.0;
    (facteur >= ZOOM_AUTO_MIN).then_some(facteur)
}

/// La page s'est-elle élargie autant que la vue depuis la mesure `avant` ? Une page à largeur
/// minimale ne bouge pas quand on dézoome ; une page élastique suit, et déborde toujours.
fn est_elastique(avant: &Ajustement, page: f64, vue: f64) -> bool {
    let gain_vue = vue - avant.vue;
    gain_vue > 1.0 && (0.8..=1.6).contains(&((page - avant.largeur) / gain_vue))
}

impl App {
    /// Message `largeurPage` de `ui/ajuster.js`.
    pub(super) fn traiter_largeur_page(&mut self, id: TabId, v: &Value) {
        let page = v["page"].as_f64().unwrap_or(0.0);
        let vue = v["vue"].as_f64().unwrap_or(0.0);
        let site = v["site"].as_str().unwrap_or("").to_string();
        let charge = v["charge"].as_bool().unwrap_or(false);
        // Barre de défilement verticale : une page en `100vw` passe dessous, rien n'est coupé.
        let barre = v["barre"].as_f64().unwrap_or(0.0).clamp(0.0, 40.0);
        // Un zoom choisi à la main vaut pour le site où il a été choisi.
        if let Some(manuel) = self.zoom_manuel.get_mut(&id) {
            match manuel {
                None => {
                    *manuel = Some(site);
                    return;
                }
                Some(s) if *s == site => return,
                Some(_) => {
                    self.zoom_manuel.remove(&id);
                }
            }
        }
        if page <= 0.0 || vue <= 0.0 {
            return;
        }
        let actuel = *self.zooms.get(&id).unwrap_or(&1.0);
        // Place disponible à 100 % : la vue mesurée est en px CSS AU ZOOM ACTUEL.
        let place = vue * actuel;
        let deborde = page > vue + barre + TOLERANCE_PX;
        let precedent = self.ajustements.get(&id).filter(|a| a.site == site).cloned();
        if precedent.as_ref().is_some_and(|a| a.elastique) {
            return;
        }
        let elastique = deborde && precedent.is_some_and(|a| est_elastique(&a, page, vue));

        let cible = if elastique {
            self.ajustements.insert(id, Ajustement { largeur: page, vue, elastique, site });
            1.0
        } else if deborde {
            // Les px CSS de la page ne dépendent pas du zoom ; ceux de la vue, si.
            match zoom_ajuste(place, page) {
                Some(f) => {
                    self.ajustements.insert(id, Ajustement { largeur: page, vue, elastique, site });
                    f
                }
                None => return, // trop large : on laisse défiler
            }
        } else {
            let Some(aj) = self.ajustements.get(&id).cloned() else { return };
            if charge && aj.site != site {
                // Autre site : on repart de 100 % (s'il déborde, il sera remesuré).
                self.ajustements.remove(&id);
                1.0
            } else {
                // Même page (ou même site) qui tient : la fenêtre a peut-être grandi.
                zoom_ajuste(place, aj.largeur).unwrap_or(actuel).max(actuel)
            }
        };
        if (cible - actuel).abs() < 0.005 {
            return;
        }
        if (cible - 1.0).abs() < 0.005 {
            self.zooms.remove(&id);
            // Une page élastique reste retenue : sinon elle serait dézoomée à la mesure suivante.
            if !elastique {
                self.ajustements.remove(&id);
            }
        } else {
            self.zooms.insert(id, cible);
        }
        if let Some(w) = self.webviews.get(&id) {
            if let Err(e) = w.zoom(cible) {
                alerte!("ajustement impossible : {e}");
                return;
            }
        }
        info!(
            "ajustement onglet {id} : page {page} px dans {vue} px → {} %{}",
            (cible * 100.0).round(),
            if elastique { " (page élastique, laissée ainsi)" } else { "" }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliexpress_tient_dans_la_place_du_rail() {
        // Mesure du 2026-11-28 : ~1 110 px de place, page de ~1 200 px.
        assert_eq!(zoom_ajuste(1110.0, 1200.0), Some(0.92));
    }

    #[test]
    fn une_page_qui_tient_reste_a_100() {
        assert_eq!(zoom_ajuste(1110.0, 1110.0), Some(1.0));
        assert_eq!(zoom_ajuste(1110.0, 1113.0), Some(1.0), "tolérance de quelques pixels");
    }

    #[test]
    fn trop_large_on_laisse_defiler() {
        assert_eq!(zoom_ajuste(800.0, 2000.0), None);
        assert_eq!(zoom_ajuste(0.0, 1200.0), None);
        assert_eq!(zoom_ajuste(f64::NAN, 1200.0), None);
    }

    #[test]
    fn une_page_qui_suit_la_vue_est_elastique() {
        let mesure = |largeur, vue| Ajustement { largeur, vue, elastique: false, site: String::new() };
        // Journal du 2026-12-23 : spotify.com, puis un site à barre de 15 px.
        assert!(est_elastique(&mesure(1621.0, 1613.0), 1637.0, 1629.0));
        assert!(est_elastique(&mesure(1628.0, 1613.0), 1644.0, 1629.0));
        // Bandeau à 110 % de la vue.
        assert!(est_elastique(&mesure(1220.0, 1110.0), 1356.0, 1233.0));
        // AliExpress : largeur minimale, la page ne bouge pas quand la vue grandit.
        assert!(!est_elastique(&mesure(1200.0, 1110.0), 1200.0, 1206.0));
        // Même vue, page qui finit de se construire : ce n'est pas de l'élasticité.
        assert!(!est_elastique(&mesure(1200.0, 1110.0), 1300.0, 1110.0));
    }

    #[test]
    fn jamais_trop_large_apres_ajustement() {
        for place in (900..1400).step_by(37) {
            for page in (1000..1700).step_by(53) {
                if let Some(f) = zoom_ajuste(place as f64, page as f64) {
                    assert!(page as f64 * f <= place as f64 + TOLERANCE_PX, "{place} {page} {f}");
                }
            }
        }
    }
}
