//! Images manquantes : apres chaque chargement de l'onglet affiche, Trame regarde si les images
//! sont arrivees. S'il en manque beaucoup, il le note au journal et recharge UNE fois sans cache.
//!
//! Pourquoi (2026-12-04, puis 2026-12-28) : Gmail reste sans icones, logo ni photo ; F5 n'y fait
//! rien, une relance de Trame repare. Cause inconnue : le journal dira quels sites ne repondent
//! pas (`en attente`) ou refusent (`cassees`). `secours_chargement` ne voit que les premiers
//! chargements qui ne finissent jamais, et ignore les fonds CSS.

use super::*;

/// Le script du releve (rend une promesse d'une chaine JSON).
const RELEVE_IMAGES: &str = include_str!("../../ui/images-manquantes.js");
/// Delai entre la fin d'un chargement et le releve : le temps que la page pose ses images.
const APRES_FIN_MS: u64 = 4_000;
/// Un chargement qui ne finit pas (une image qui ne repond jamais suffit) est releve quand meme.
const SANS_FIN_MS: u64 = 20_000;
/// Releves de plus tant que les images continuent d'arriver (connexion lente).
const RELEVES_MAX: u8 = 4;
/// Il manque « beaucoup » d'images : au moins ce nombre, et au moins la moitie. Quelques images
/// refusees (publicites filtrees par le DNS) sont normales.
const MANQUANTES_MIN: u64 = 4;

/// Le releve attendu d'un onglet.
#[derive(Clone, Copy)]
pub(super) struct ReleveAttendu {
    quand: u64,
    essai: u8,
}

/// Ou en est la relance d'un site.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Relance {
    /// Rechargee sans cache, le releve suivant dira si cela a suffi.
    EnCours,
    /// N'a rien change : plus de relance de ce site jusqu'a la fermeture de Trame.
    Inutile,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Releve {
    adresse: String,
    total: u64,
    attente: u64,
    cassees: u64,
    sites_attente: String,
    sites_cassees: String,
    progresse: bool,
    saisie: bool,
    lecture: bool,
    document: String,
    service_worker: String,
}

#[derive(PartialEq, Debug)]
enum Verdict {
    Rien,
    /// Les images sont revenues apres la relance.
    Reparee,
    /// Les images arrivent encore : regarder de nouveau.
    Patienter,
    Relancer,
    /// Il faudrait relancer, mais la page perdrait quelque chose.
    Retenir(&'static str),
    /// La relance n'a rien change.
    Echec,
    /// Deja relancee sans succes : on le note, sans plus.
    DejaTentee,
}

fn juger(r: &Releve, essai: u8, relance: Option<Relance>, formulaire: bool) -> Verdict {
    let manquantes = r.attente + r.cassees;
    if manquantes < MANQUANTES_MIN || manquantes * 2 < r.total {
        return if relance == Some(Relance::EnCours) { Verdict::Reparee } else { Verdict::Rien };
    }
    if r.progresse && essai < RELEVES_MAX {
        return Verdict::Patienter;
    }
    match relance {
        Some(Relance::EnCours) => Verdict::Echec,
        Some(Relance::Inutile) => Verdict::DejaTentee,
        None if formulaire => Verdict::Retenir("page issue d'un formulaire"),
        None if r.saisie => Verdict::Retenir("saisie en cours"),
        None if r.lecture => Verdict::Retenir("lecture en cours"),
        None => Verdict::Relancer,
    }
}

fn sans_ancre(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

impl App {
    /// Un chargement commence ou finit (`sur_chargement`) : prevoir le releve.
    pub(super) fn prevoir_releve_images(&mut self, id: TabId, termine: bool) {
        let quand = maintenant_ms() + if termine { APRES_FIN_MS } else { SANS_FIN_MS };
        self.releves_images.insert(id, ReleveAttendu { quand, essai: 1 });
    }

    /// Seul l'onglet affiche est releve : une page cachee ne charge pas tout. Les autres
    /// attendent leur tour.
    pub(super) fn images_tick(&mut self, now: u64) {
        let webviews = &self.webviews;
        self.releves_images.retain(|id, _| webviews.contains_key(id));
        self.documents_envoyes.retain(|id, _| webviews.contains_key(id));
        let visible = self.actif.filter(|_| !self.vue_trame && !self.window.is_minimized());
        for (id, r) in self.releves_images.iter_mut() {
            if Some(*id) != visible {
                r.quand = r.quand.max(now + APRES_FIN_MS);
            }
        }
        let Some(id) = visible else { return };
        let Some(r) = self.releves_images.get(&id).copied().filter(|r| now >= r.quand) else { return };
        self.releves_images.remove(&id);
        // Navigation privee : rien au journal, donc pas de releve.
        let Some(o) = self.trouver(id) else { return };
        let web = o.url.starts_with("http://") || o.url.starts_with("https://");
        if !web || self.session.fils.iter().any(|f| f.id == o.fil && f.prive) {
            return;
        }
        if let Some(w) = self.webviews.get(&id) {
            crate::moteur_ext::evaluer_promesse(w, RELEVE_IMAGES, self.proxy.clone(), move |json| {
                UserEvent::ImagesRelevees { onglet: id, essai: r.essai, json }
            });
        }
    }

    pub(super) fn sur_images_relevees(&mut self, id: TabId, essai: u8, json: &str) {
        let Ok(r) = serde_json::from_str::<Releve>(json) else { return };
        let site = urls::domaine_enregistrable(&r.adresse);
        // L'onglet est parti ailleurs, ou n'est plus affiche, pendant l'observation.
        if self.actif != Some(id) || self.trouver(id).map(|o| o.domaine()) != Some(site.clone()) {
            return;
        }
        let formulaire = self.documents_envoyes.get(&id).is_some_and(|u| sans_ancre(u) == sans_ancre(&r.adresse));
        let verdict = juger(&r, essai, self.relances_images.get(&site).copied(), formulaire);
        if !matches!(verdict, Verdict::Rien | Verdict::Reparee | Verdict::Patienter) {
            // Des sites, jamais d'adresse : le journal part dans le « Rapport pour Claude ».
            alerte!(
                "onglet {id} : images manquantes sur {site} : {} sur {} — en attente {} ({}), cassees {} ({}) ; document {}, service worker {}",
                r.attente + r.cassees, r.total, r.attente, r.sites_attente, r.cassees, r.sites_cassees, r.document, r.service_worker
            );
        }
        match verdict {
            Verdict::Rien | Verdict::DejaTentee => {}
            Verdict::Reparee => {
                info!("onglet {id} : images revenues sur {site} apres la relance sans cache");
                self.relances_images.remove(&site);
            }
            Verdict::Patienter => {
                self.releves_images.insert(id, ReleveAttendu { quand: maintenant_ms() + APRES_FIN_MS, essai: essai + 1 });
            }
            Verdict::Retenir(raison) => {
                info!("onglet {id} : pas de relance sans cache ({raison})");
                self.signaler("Des images manquent sur cette page. Ctrl+F5 la recharge entièrement.");
            }
            Verdict::Echec => {
                info!("onglet {id} : la relance sans cache n'a rien change sur {site}");
                self.relances_images.insert(site, Relance::Inutile);
                self.signaler("Les images de cette page n'arrivent toujours pas. Fermer et rouvrir Trame peut aider.");
            }
            Verdict::Relancer => {
                info!("onglet {id} : relance sans cache de {site}");
                self.relances_images.insert(site, Relance::EnCours);
                // Le filet du premier chargement ne doit pas recharger une seconde fois.
                self.secours_faits.insert(id);
                if let Some(w) = self.webviews.get(&id) {
                    crate::moteur_ext::recharger_sans_cache(w);
                }
                self.signaler("Des images manquaient : page rechargée sans le cache.");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn releve(total: u64, attente: u64, cassees: u64) -> Releve {
        Releve { total, attente, cassees, ..Default::default() }
    }

    #[test]
    fn quelques_images_absentes_ne_relancent_pas() {
        assert_eq!(juger(&releve(0, 0, 0), 1, None, false), Verdict::Rien);
        assert_eq!(juger(&releve(3, 3, 0), 1, None, false), Verdict::Rien);
        assert_eq!(juger(&releve(40, 0, 12), 1, None, false), Verdict::Rien);
    }

    #[test]
    fn une_seule_relance_par_site() {
        let r = releve(10, 6, 2);
        assert_eq!(juger(&r, 1, None, false), Verdict::Relancer);
        assert_eq!(juger(&r, 1, Some(Relance::EnCours), false), Verdict::Echec);
        assert_eq!(juger(&r, 1, Some(Relance::Inutile), false), Verdict::DejaTentee);
        assert_eq!(juger(&releve(10, 0, 0), 1, Some(Relance::EnCours), false), Verdict::Reparee);
    }

    #[test]
    fn une_page_lente_a_du_temps() {
        let r = Releve { progresse: true, ..releve(10, 8, 0) };
        assert_eq!(juger(&r, 1, None, false), Verdict::Patienter);
        assert_eq!(juger(&r, RELEVES_MAX, None, false), Verdict::Relancer);
    }

    #[test]
    fn rien_n_est_perdu_par_la_relance() {
        assert!(matches!(juger(&releve(9, 9, 0), 1, None, true), Verdict::Retenir(_)));
        let saisie = Releve { saisie: true, ..releve(9, 9, 0) };
        assert!(matches!(juger(&saisie, 1, None, false), Verdict::Retenir(_)));
        let lecture = Releve { lecture: true, ..releve(9, 9, 0) };
        assert!(matches!(juger(&lecture, 1, None, false), Verdict::Retenir(_)));
    }
}
