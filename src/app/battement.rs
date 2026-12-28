//! Battement : ce que Trame fait à chaque tour (veille, mémoire, pause, sauvegarde).
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- battement

    pub fn tick(&mut self) {
        let now = maintenant_ms();
        let dt = now.saturating_sub(self.dernier_tick).max(1) as f64;
        self.dernier_tick = now;

        let actif = self.actif;
        let mut endormir: Vec<TabId> = Vec::new();
        if self.reglages.veille_auto {
            for o in self.session.onglets.iter_mut() {
                vitality::decroitre(o, dt, now);
                if Some(o.id) != actif && o.eveille && vitality::doit_dormir(o) {
                    endormir.push(o.id);
                }
            }
        } else {
            for o in self.session.onglets.iter_mut() {
                vitality::decroitre(o, dt, now);
            }
        }

        // Budget : on ne garde pas plus de `budget` webviews vivantes.
        let budget = self.budget_courant();
        let mut vivantes = self.webviews.len();
        if vivantes > budget {
            let mut candidats: Vec<(TabId, f32)> = self
                .webviews
                .keys()
                .copied()
                .filter(|id| Some(*id) != actif && !endormir.contains(id) && !self.incrustes.contains(id))
                // Un épinglé (Gmail, une messagerie) doit rester vivant pour recevoir.
                .filter(|id| !self.trouver(*id).map(|o| o.epingle).unwrap_or(false))
                .map(|id| (id, self.trouver(id).map(|o| o.vitalite).unwrap_or(0.0)))
                .collect();
            candidats.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));
            for (id, _) in candidats {
                if vivantes <= budget {
                    break;
                }
                endormir.push(id);
                vivantes -= 1;
            }
        }

        let mut effectivement = 0usize;
        for id in endormir {
            if self.endormir(id) {
                effectivement += 1;
            }
        }
        if effectivement > 0 {
            if now.saturating_sub(self.dernier_toast) > 20_000 {
                self.dernier_toast = now;
                self.signaler(&format!(
                    "{effectivement} onglet(s) en veille — un clic les reveille, rien n'est ferme."
                ));
            }
            self.marquer_modifie();
            self.pousser_etat();
        }

        // Plein écran écarté juste après une sortie : la garde passée, on relit l'état réel.
        if let Some((id, quand)) = self.plein_ecran_a_revoir {
            if now >= quand {
                self.plein_ecran_a_revoir = None;
                let encore = self.webviews.get(&id).map(crate::moteur_ext::est_plein_ecran).unwrap_or(false);
                if encore && self.plein_ecran.is_none() {
                    info!("onglet {id} : plein ecran confirme apres coup");
                    self.sur_plein_ecran(id, true);
                }
            }
        }

        self.ajuster_memoire(now);
        self.relire_icone_affichee(now);
        self.relire_icones_carnet(now);
        self.secours_chargement(now);
        self.images_tick(now);
        self.relever_liens_externes();
        self.outils_tick(now);
        self.aide_tick();
        self.depannage_tick(now);
        self.sauvegarde_auto_tick(now);
        // Une seule tentative de plus sur les profils prives, quelques secondes apres le
        // demarrage : Chromium peut avoir recree le dossier de celui qu'il connaissait. Insister
        // davantage ne converge pas (il le recree a chaque effacement) — le demarrage suivant
        // reprend le travail, et c'est sans consequence : le dossier recree est vide.
        if self.purge_prives_prochain != 0 && now >= self.purge_prives_prochain {
            self.purge_prives_prochain = 0;
            let dossier = self.profil.dossier_webview2();
            purger_profils_prives(&dossier);
        }
        // 8 s au lieu de 3 : chaque sauvegarde fait un `fsync` (ecriture atomique), et pendant
        // une lecture on marque l'etat modifie a chaque defilement — soit un fsync toutes les
        // 3 s pour une position de lecture. La session est de toute facon sauvegardee a la
        // fermeture ; le pire cas d'un plantage est de perdre 8 s de position, pas des onglets.
        if self.modifie && now.saturating_sub(self.derniere_sauvegarde) > 8_000 {
            self.sauver();
        }

        // Garde-fou de taille : si un evenement de redimensionnement s'est perdu (fenetre
        // deplacee entre deux ecrans, maximisation, changement de DPI), les webviews
        // garderaient l'ancienne taille et la page serait rognee. On compare, on reapplique.
        // Jamais quand la fenêtre est réduite : sa taille symbolique (144x19) ne correspond
        // jamais, `redimensionner` l'ignore, et la ligne revenait chaque seconde — 153 000
        // lignes dans le journal de Clément au 2026-12-11.
        let taille = self.window.inner_size();
        if !self.window.is_minimized()
            && (taille.width != self.derniere_taille.0 || taille.height != self.derniere_taille.1)
        {
            info!(
                "taille de fenetre : {:?} -> {}x{}",
                self.derniere_taille, taille.width, taille.height
            );
            self.redimensionner();
        }

        // Le site de chaque onglet EPINGLE, tenu a jour pour le garde de navigation (un epingle
        // garde son site, choix de Clement du 2026-12-13). Le premier site vu est celui de
        // l'epinglage ou de la restauration ; il ne suit PAS une navigation explicite dans la
        // barre d'adresse, sinon la tuile se ferait remplacer en douce — c'est le defaut d'origine.
        let epingles: Vec<(TabId, String)> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.epingle)
            .map(|o| (o.id, o.domaine()))
            .collect();
        if let Ok(mut carte) = self.sites_epingles.lock() {
            carte.retain(|id, _| epingles.iter().any(|(i, _)| i == id));
            for (id, site) in &epingles {
                carte.entry(*id).or_insert_with(|| site.clone());
            }
        }
        // Les fenetres autorisees par l'utilisateur, pour les gardes de creation de fenetre.
        if let Ok(mut autorisees) = self.fenetres_autorisees.lock() {
            autorisees.clear();
            for domaine in &self.reglages.fenetres_autorisees {
                autorisees.insert(domaine.clone());
            }
        }

        if !self.epingles_reveilles && now.saturating_sub(self.demarrage_ms) > 5_000 {
            self.epingles_reveilles = true;
            let dormants: Vec<TabId> = self
                .session
                .onglets
                .iter()
                .filter(|o| o.epingle && Some(o.id) != self.actif && !self.webviews.contains_key(&o.id))
                .map(|o| o.id)
                .collect();
            for id in dormants {
                info!("onglet {id} : épinglé, réveillé au démarrage");
                self.reveiller(id);
            }
            if let Some(id) = self.actif {
                self.montrer_seul(id, !self.vue_trame);
            }
        }

        // Verification unique que l'interface a bien demarre.
        if !self.surfaces_verifiees && now.saturating_sub(self.demarrage_ms) > 3_000 {
            self.surfaces_verifiees = true;
            self.verifier_surfaces();
        }
    }

    pub fn memoire(&mut self, mut mesure: probe::Mesure) {
        // Sonde `TRAME_MEMOIRE_LIBRE=<Mo>` (diagnostic) : simule un PC a court de memoire, pour
        // eprouver le budget adapte sans saturer la machine de test.
        if let Some(simulee) = std::env::var("TRAME_MEMOIRE_LIBRE")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
        {
            mesure.dispo_mo = simulee;
        }
        let variation = (mesure.mo - self.memoire_mo).abs();
        let variation_ext = (mesure.extensions_mo - self.derniere_mesure.extensions_mo).abs();
        self.memoire_mo = mesure.mo;
        self.memoire_processus = mesure.processus;
        self.derniere_mesure = mesure;

        // Budget adapte a la memoire libre : calcule ICI, a la mesure, et pas a chaque battement
        // (sinon une memoire libre perimee ferait endormir des onglets en rafale).
        if self.reglages.budget_auto {
            let plafond = self.reglages.budget_borne();
            let permis = budget_adapte(plafond, self.webviews.len(), mesure.dispo_mo);
            if Some(permis) != self.budget_memoire {
                if permis < plafond {
                    info!(
                        "memoire libre {:.0} Mo : {permis} onglet(s) ouvert(s) au plus (plafond {plafond})",
                        mesure.dispo_mo
                    );
                } else if self.budget_memoire.map(|b| b < plafond).unwrap_or(false) {
                    info!("memoire libre {:.0} Mo : retour au plafond ({plafond})", mesure.dispo_mo);
                }
                self.budget_memoire = Some(permis);
            }
        } else {
            self.budget_memoire = None;
        }

        // Cout d'une extension, par difference, 12 s apres son allumage ou son extinction.
        if let Some((id, avant, t0, allumage)) = self.mesure_extension.clone() {
            if maintenant_ms().saturating_sub(t0) >= 12_000 {
                self.mesure_extension = None;
                let ecart = if allumage {
                    mesure.extensions_mo - avant
                } else {
                    avant - mesure.extensions_mo
                };
                if ecart >= 1.0 {
                    info!(
                        "extension {id} : {:.0} Mo mesures ({})",
                        ecart,
                        if allumage { "a l'allumage" } else { "liberes a l'extinction" }
                    );
                    self.reglages.extensions_cout.insert(
                        id,
                        CoutExtension {
                            mo: (ecart * 10.0).round() / 10.0,
                            quand: maintenant_ms(),
                        },
                    );
                    self.profil.sauver_reglages(&self.reglages);
                    self.pousser_etat();
                } else {
                    info!("extension {id} : ecart de memoire non significatif ({ecart:.1} Mo), rien n'est note");
                }
            }
        }

        if variation > 8.0 || variation_ext > 4.0 {
            self.pousser_budget();
        }
    }

    /// Nombre d'onglets ouverts permis maintenant : le plafond choisi, abaisse par la memoire
    /// libre quand le reglage automatique est actif.
    pub(super) fn budget_courant(&self) -> usize {
        let plafond = self.reglages.budget_borne();
        match (self.reglages.budget_auto, self.budget_memoire) {
            (true, Some(permis)) => permis.min(plafond),
            _ => plafond,
        }
    }

    pub(super) fn marquer_modifie(&mut self) {
        self.modifie = true;
    }

    pub fn sauver(&mut self) {
        // Les adresses changees sans rechargement (YouTube) : sinon la session rouvrirait
        // l'accueil du site au lieu de la video.
        // Moteur arrete : plus personne pour repondre, les dernieres adresses connues suffisent.
        if self.moteur_perdu.is_none() {
            let vivants: Vec<TabId> = self.webviews.keys().copied().collect();
            for id in vivants {
                self.actualiser_adresse(id);
            }
        }
        self.session.rail_replie = self.rail_replie;
        self.session.actif = self.actif;
        // On ne touche JAMAIS a l'etat d'execution en memoire : la copie persistee n'a pas
        // a connaitre les webviews vivantes, mais l'application, elle, en a besoin.
        // Les fils prives sont retires ici, et nulle part ailleurs : ce qui n'est pas ecrit ne
        // peut pas etre relu au demarrage suivant.
        let mut session = crate::model::session_sans_prives(&self.session);
        for o in session.onglets.iter_mut() {
            o.eveille = false;
            o.chargement = false;
        }
        self.profil.sauver_session(&session);
        self.profil.sauver_ext_storage(&self.ext_storage);
        self.derniere_sauvegarde = maintenant_ms();
        self.modifie = false;
    }
}
