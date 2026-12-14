//! Installer des extensions, sauvegarder et restaurer le profil.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- installateur d'extensions

    /// Installe depuis une saisie libre : identifiant, ou lien de fiche du Chrome Web Store.
    pub(super) fn installer_extension_magasin(&mut self, saisie: &str) {
        let Some(id) = crate::crx::identifiant(saisie) else {
            self.signaler(
                "Identifiant introuvable : collez les 32 caractères de l'extension, ou le lien \
                 de sa fiche sur le Chrome Web Store.",
            );
            return;
        };
        self.lancer_installation(installation::Demande::Magasin {
            id,
            source: "magasin".into(),
        });
    }

    // ---------------------------------------------------------------- sauvegarde du profil

    // Sauvegarde, restauration et echange de favoris tournent dans un fil annexe : les trois
    // passent par le selecteur de Windows, qui **bloque** le fil appelant. Sur la boucle
    // d'evenements, la fenetre entiere se figerait — c'est la lecon des 24 s d'installation
    // d'uBlock Origin Lite (voir `installation.rs`).
    // ---- sauvegarde automatique (voir `sauvegarde_auto.rs`)

    /// Le dossier des sauvegardes automatiques, cree au besoin. `None` si l'utilisateur n'en a
    /// pas choisi — auquel cas **rien ne part** : on ne devine pas ou mettre une sauvegarde.
    pub(super) fn dossier_sauvegardes(&mut self) -> Option<PathBuf> {
        let choisi = self.reglages.dossier_sauvegardes.trim().to_string();
        if choisi.is_empty() {
            return None;
        }
        let dossier = PathBuf::from(choisi);
        if !dossier.is_dir() {
            // Recree a la demande : un dossier choisi puis efface ne doit pas arreter
            // l'automatisation sans le dire.
            if let Err(e) = std::fs::create_dir_all(&dossier) {
                alerte!(
                    "sauvegarde automatique : dossier {} inutilisable ({e})",
                    dossier.display()
                );
                return None;
            }
        }
        Some(dossier)
    }

    /// Appele a chaque battement : ecrit la sauvegarde si elle est due.
    pub(super) fn sauvegarde_auto_tick(&mut self, now: u64) {
        if !self.reglages.sauvegarde_auto_prete() || self.auto_en_cours.is_some() {
            return;
        }
        if now < self.auto_prochain_essai {
            return;
        }
        let heures = self.reglages.sauvegarde_heures_bornees();
        if !crate::sauvegarde_auto::due(self.auto_etat.derniere_ms, heures, now) {
            return;
        }
        let Some(dossier) = self.dossier_sauvegardes() else {
            // Pas de dossier utilisable : on reessaie dans une heure plutot qu'a chaque battement.
            self.auto_prochain_essai = now + 3_600_000;
            return;
        };
        let chemin = dossier.join(crate::sauvegarde_auto::nom_maintenant());
        info!("sauvegarde automatique : ecriture de {}", chemin.display());
        self.auto_en_cours = Some(chemin.clone());
        self.lancer_sauvegarde(crate::sauvegarde::Demande::Sauver {
            chemin: Some(chemin),
            contenus: crate::sauvegarde::cles_par_defaut(),
            options: Default::default(),
            nom: None,
        });
    }

    /// « Sauvegarder maintenant » : la meme chose, tout de suite, sans attendre l'echeance.
    pub(super) fn sauvegarder_maintenant(&mut self) {
        if self.auto_en_cours.is_some() {
            self.signaler("Une sauvegarde automatique est déjà en cours.");
            return;
        }
        let Some(dossier) = self.dossier_sauvegardes() else {
            self.signaler("Choisissez d'abord un dossier de sauvegarde.");
            return;
        };
        let chemin = dossier.join(crate::sauvegarde_auto::nom_maintenant());
        info!("sauvegarde a la demande : ecriture de {}", chemin.display());
        self.auto_en_cours = Some(chemin.clone());
        self.lancer_sauvegarde(crate::sauvegarde::Demande::Sauver {
            chemin: Some(chemin),
            contenus: crate::sauvegarde::cles_par_defaut(),
            options: Default::default(),
            nom: None,
        });
    }

    /// Fin d'une sauvegarde automatique : etat tenu a jour, rotation, et ce qu'on en dit.
    pub(super) fn fin_sauvegarde_auto(&mut self, issue: crate::sauvegarde::Issue) {
        use crate::sauvegarde::Issue;
        let attendu = self.auto_en_cours.take();
        match issue {
            Issue::Sauvegardee {
                chemin,
                octets,
                contenus,
            } => {
                let nom = chemin
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.auto_etat = crate::sauvegarde_auto::Etat {
                    derniere_ms: maintenant_ms(),
                    fichier: nom.clone(),
                    erreur: String::new(),
                    effaces: 0,
                };
                // La rotation ne vient qu'APRES une ecriture reussie : un echec ne doit pas
                // emporter les archives precedentes.
                if let Some(dossier) = chemin.parent() {
                    let (effacees, _) =
                        crate::sauvegarde_auto::epurer(dossier, self.reglages.sauvegarde_garder_bornees());
                    self.auto_etat.effaces = effacees;
                    if effacees > 0 {
                        info!("sauvegarde automatique : {effacees} ancienne(s) archive(s) effacee(s)");
                    }
                }
                if let Err(e) = crate::sauvegarde_auto::ecrire(self.profil.racine(), &self.auto_etat) {
                    alerte!("sauvegarde automatique : etat non ecrit ({e})");
                }
                info!(
                    "sauvegarde automatique faite : {contenus} contenu(s), {octets} octets -> {}",
                    chemin.display()
                );
                self.signaler(&format!(
                    "Sauvegarde automatique — {:.0} Ko : {nom}",
                    octets as f64 / 1024.0
                ));
            }
            Issue::Echec(motif) => {
                self.auto_etat.erreur = motif.clone();
                let _ = crate::sauvegarde_auto::ecrire(self.profil.racine(), &self.auto_etat);
                alerte!(
                    "sauvegarde automatique : echec ({motif}) — cible {}, nouvel essai dans une heure",
                    attendu.map(|c| c.display().to_string()).unwrap_or_default()
                );
                self.signaler(&format!("Sauvegarde automatique impossible : {motif}"));
                self.auto_prochain_essai = maintenant_ms() + 3_600_000;
            }
            Issue::Annulee => {
                info!("sauvegarde automatique annulee");
                self.auto_prochain_essai = maintenant_ms() + 3_600_000;
            }
            autre => info!("sauvegarde automatique : issue inattendue {autre:?}"),
        }
        self.pousser_etat();
    }

    /// Duplique un onglet : la meme adresse, dans le **meme fil**, juste apres l'original.
    ///
    /// L'onglet nait avec son fil impose (`ouvrir_onglet_dans`) : la webview est donc construite
    /// avec le bon profil, y compris dans un fil cloisonne ou prive.
    pub(super) fn dupliquer_onglet(&mut self, id: TabId) {
        let Some((url, fil)) = self.trouver(id).map(|o| (o.url.clone(), o.fil)) else {
            return;
        };
        let nouveau = self.ouvrir_onglet_dans(url, Declencheur::Lien, Some(id), Some(fil));
        info!("onglet {id} duplique en {nouveau} (fil {fil})");
        self.signaler("Onglet dupliqué — même fil, juste à côté.");
    }

    /// Ouvre un lien de l'onglet `origine` dans un **nouvel onglet juste a cote** : meme fil
    /// (donc meme profil, prive ou cloisonne compris), apres l'origine et les onglets deja ouverts
    /// depuis elle. C'est le geste « je quitte le site » (`lienACote` de `ui/raccourcis.js`).
    pub(super) fn ouvrir_lien_a_cote(&mut self, origine: TabId, url: String, premier_plan: bool) {
        let maintenant = maintenant_ms();
        // Une page ne peut pas ouvrir des onglets en rafale : un toutes les 300 ms au plus.
        if maintenant.saturating_sub(self.dernier_lien_a_cote) < 300 {
            return;
        }
        self.dernier_lien_a_cote = maintenant;
        let Some(fil) = self.trouver(origine).map(|o| o.fil) else {
            return;
        };
        let id = self.ouvrir_onglet_mode(url, Declencheur::Lien, Some(origine), Some(fil), premier_plan);
        if let Some(pos) = self.session.onglets.iter().position(|o| o.id == id) {
            let onglet = self.session.onglets.remove(pos);
            let mut apres = self
                .session
                .onglets
                .iter()
                .position(|o| o.id == origine)
                .map(|p| p + 1)
                .unwrap_or(self.session.onglets.len());
            // Deux liens ouverts depuis la meme page se rangent dans l'ordre des clics.
            while apres < self.session.onglets.len() && self.session.onglets[apres].parent == Some(origine) {
                apres += 1;
            }
            self.session.onglets.insert(apres, onglet);
        }
        info!(
            "onglet {origine} : lien vers {} ouvert a cote ({id}, {})",
            urls::affichage_court(&self.trouver(id).map(|o| o.url.clone()).unwrap_or_default()),
            if premier_plan { "premier plan" } else { "arriere-plan" }
        );
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Ferme tous les onglets du **meme fil**, sauf celui-ci.
    ///
    /// C'est la version utile de « fermer les autres » : fermer tout ce que le navigateur tient
    /// serait une autre action, plus dangereuse. `Ctrl+Maj+T` rouvre ce qui vient d'etre ferme.
    pub(super) fn fermer_autres_onglets(&mut self, id: TabId) {
        let Some(fil) = self.trouver(id).map(|o| o.fil) else {
            return;
        };
        let autres: Vec<TabId> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.fil == fil && o.id != id && !o.epingle)
            .map(|o| o.id)
            .collect();
        let n = autres.len();
        for autre in autres {
            self.fermer_onglet(autre);
        }
        if n > 0 {
            info!("onglet {id} : {n} autre(s) onglet(s) du fil {fil} ferme(s)");
            self.signaler(&format!("{n} onglet(s) fermé(s) — Ctrl+Maj+T les rouvre."));
            self.marquer_modifie();
            self.pousser_etat();
        }
    }

    /// Vrai si ce fil est une navigation privee.
    pub(super) fn fil_est_prive(&self, fil: ThreadId) -> bool {        self.session
            .fils
            .iter()
            .find(|f| f.id == fil)
            .map(|f| f.prive)
            .unwrap_or(false)
    }

    /// Vrai si cet onglet vit dans une navigation privee (donc : rien ne se garde).
    pub(super) fn onglet_prive(&self, onglet: TabId) -> bool {
        self.trouver(onglet)
            .map(|o| self.fil_est_prive(o.fil))
            .unwrap_or(false)
    }

    /// Le fil prive de la session, s'il existe encore.
    pub(super) fn fil_prive(&self) -> Option<ThreadId> {
        self.session.fils.iter().find(|f| f.prive).map(|f| f.id)
    }

    /// Ouvre un onglet en **navigation privee** : un fil a part, un profil WebView2 jetable
    /// (cookies et connexions propres, effaces a la fermeture), des onglets jamais ecrits dans
    /// la session, et rien dans l'historique ni dans la memoire de lecture.
    pub(super) fn ouvrir_prive(&mut self) {
        let fil = match self.fil_prive() {
            Some(f) => f,
            None => {
                let id = self.prochain_id_fil();
                self.session.fils.push(Fil::prive(id, maintenant_ms()));
                info!("navigation privee : fil {id} (profil WebView2 jetable)");
                id
            }
        };
        // L'onglet nait DIRECTEMENT dans le fil prive : sa webview est creee plus bas, avec le
        // profil jetable. Le deplacer apres coup le laisserait dans le profil principal.
        let onglet = self.ouvrir_onglet_dans(
            urls::NOUVEL_ONGLET.to_string(),
            Declencheur::Saisie,
            None,
            Some(fil),
        );
        self.activer(onglet);
        self.signaler("Navigation privée : onglets, cookies et historique disparaissent à la fermeture.");
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Efface les profils prives une fois qu'aucune webview ne les tient.
    pub(super) fn purger_prives(&mut self) {
        let dossier = self.profil.dossier_webview2();
        // Les webviews d'un fil prive doivent etre detruites AVANT : un dossier ouvert par le
        // moteur ne se laisse pas effacer.
        purger_profils_prives(&dossier);
    }

    pub(super) fn lancer_sauvegarde(&mut self, demande: crate::sauvegarde::Demande) {
        // Une sauvegarde doit refleter le moment du clic. La session n'est ecrite qu'a l'arret,
        // ou toutes les 8 s par le battement (voir `tick`) : sans cette materialisation, une
        // sauvegarde faite juste apres avoir ouvert trois onglets les aurait ignores, sans que
        // rien ne le dise.
        if matches!(demande, crate::sauvegarde::Demande::Sauver { .. }) {
            self.sauver();
        }
        let racine = self.profil.racine().to_path_buf();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let issue = crate::sauvegarde::executer(&racine, demande);
            let _ = proxy.send_event(UserEvent::Sauvegarde(issue));
        });
    }

    /// Une sauvegarde, une restauration ou un import de favoris vient de se terminer.
    pub(super) fn fin_sauvegarde(&mut self, issue: crate::sauvegarde::Issue) {
        use crate::sauvegarde::Issue;
        // Une sauvegarde automatique se juge autrement : elle n'a pas de clic derriere elle, donc
        // pas de message a confirmer — mais un etat a tenir a jour et une rotation a faire.
        if self.auto_en_cours.is_some() {
            return self.fin_sauvegarde_auto(issue);
        }
        match issue {
            Issue::Sauvegardee {
                chemin,
                octets,
                contenus,
            } => {
                info!(
                    "sauvegarde terminee : {contenus} contenu(s), {octets} octets -> {}",
                    chemin.display()
                );
                self.signaler(&format!(
                    "Sauvegarde de {contenus} contenu(s) — {:.0} Ko : {}",
                    octets as f64 / 1024.0,
                    chemin.display()
                ));
            }
            Issue::AConfirmer {
                chemin,
                resume,
                contenus,
                choix,
            } => {
                // Rien n'est applique ici : c'est le demarrage suivant qui le fera, une fois
                // Trame ferme (sinon la sauvegarde de sortie ecraserait `session.json`).
                self.restauration = Some((chemin, resume, contenus));
                self.restauration_choix = Some(choix);
                self.pousser_etat();
            }
            Issue::FavorisExportes { chemin, nombre } => {
                self.signaler(&format!(
                    "{nombre} favori(s) exporté(s) — {}. Ce fichier s'importe dans Chrome, Edge ou Firefox.",
                    chemin.display()
                ));
            }
            Issue::FavorisImportes(favoris) => {
                let (ajoutes, doublons) = crate::sauvegarde::fusionner_favoris(&mut self.favoris, favoris);
                if ajoutes > 0 {
                    self.profil
                        .sauver_liste(&self.profil.fichier_favoris(), &self.favoris);
                }
                let reste = if doublons > 0 {
                    format!(" ({doublons} déjà présent(s))")
                } else {
                    String::new()
                };
                self.signaler(&format!("{ajoutes} favori(s) importé(s){reste}."));
                self.pousser_etat();
            }
            Issue::Annulee => info!("sauvegarde : choix annule"),
            Issue::Echec(e) => {
                alerte!("sauvegarde : echec ({e})");
                self.signaler(&format!("Sauvegarde : {e}"));
            }
        }
    }

    /// Trame doit-il se fermer ? (une restauration attend le prochain demarrage)
    pub fn a_quitter(&self) -> bool {
        self.quitter
    }

    /// Lance une installation dans un fil annexe : la fenetre reste vivante pendant le
    /// telechargement et la decompression. L'issue revient en `UserEvent::Installation`.
    pub(super) fn lancer_installation(&mut self, demande: installation::Demande) {
        let libelle = demande.libelle();
        if self.installations.iter().any(|l| l == &libelle) {
            self.signaler("Cette installation est déjà en cours.");
            return;
        }
        match &demande {
            installation::Demande::Magasin { .. } => {
                self.signaler("Téléchargement de l'extension depuis le Chrome Web Store…")
            }
            installation::Demande::Fichier { chemin: None, .. } => {}
            _ => self.signaler("Installation de l'extension…"),
        }
        self.installations.push(libelle.clone());
        self.pousser_etat();
        let actives = self.extensions_chrome.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let issue = installation::executer(&actives, demande);
            let _ = proxy.send_event(UserEvent::Installation { libelle, issue });
        });
    }

    /// Une installation vient de se terminer : on charge l'extension dans le moteur, sans
    /// redemarrer.
    pub(super) fn fin_installation(&mut self, libelle: String, issue: installation::Issue) {
        self.installations.retain(|l| l != &libelle);
        self.invalider_extensions_chrome();
        match issue {
            installation::Issue::Installee(i) => {
                info!(
                    "extension installee : {} « {} » ({} octets, CRX v{}, source {}) -> {}",
                    i.id,
                    i.nom,
                    i.octets,
                    i.version_crx,
                    i.source,
                    i.dossier.display()
                );
                self.noms_en_attente.insert(i.id.clone(), i.nom.clone());
                // Page d'accueil ouverte par l'extension a son installation (`onInstalled`).
                self.noter_geste_extension(std::time::Duration::from_secs(30));
                self.operer_moteur(&i.id, OperationMoteur::Charger);
                // Installee depuis un fil cloisonne (« Ajouter a Chrome » sur une fiche ouverte
                // dans ce fil) : elle y est voulue, on l'y active aussi.
                let fil = self.actif.and_then(|a| self.trouver(a)).map(|o| o.fil);
                if let Some(fil) = fil.filter(|f| self.cloison_du_fil(*f).is_some()) {
                    self.cloison_extension(fil, &i.id, true);
                }
            }
            installation::Issue::Annulee => info!("choix de fichier annule"),
            installation::Issue::Echec(e) => {
                alerte!("installation impossible ({libelle}) : {e}");
                self.signaler(&format!("Installation impossible : {e}"));
            }
        }
        self.pousser_etat();
    }

    /// Aligne le moteur de WebView2 sur le disque, tout de suite.
    pub(super) fn operer_moteur(&mut self, id: &str, operation: OperationMoteur) {
        if self.barre.is_none() {
            self.signaler("Le moteur d'extensions est indisponible : le changement prendra effet au redémarrage.");
            return;
        }
        let proxy = self.proxy.clone();
        let dossier = self.extensions_chrome.join(id);
        let nom = self.nom_extension_chrome(id);
        info!("moteur d'extensions : {operation:?} {id}");
        // Mesure du cout par difference : la memoire des processus d'extension maintenant, puis
        // 12 s apres l'operation (voir `memoire`).
        let allumage = match operation {
            OperationMoteur::Charger | OperationMoteur::Allumer => Some(true),
            OperationMoteur::Eteindre => Some(false),
            OperationMoteur::Retirer => None,
        };
        if let Some(allumage) = allumage {
            self.mesure_extension = Some((
                id.to_string(),
                self.derniere_mesure.extensions_mo,
                maintenant_ms(),
                allumage,
            ));
        }
        let Some(barre) = self.barre.as_ref() else { return };
        match operation {
            OperationMoteur::Charger => crate::moteur_ext::ajouter(barre, proxy, &dossier, id),
            OperationMoteur::Allumer => {
                crate::moteur_ext::allumer(barre, proxy, id, &nom, true, Some(&dossier))
            }
            OperationMoteur::Eteindre => {
                crate::moteur_ext::allumer(barre, proxy, id, &nom, false, None)
            }
            OperationMoteur::Retirer => crate::moteur_ext::retirer(barre, proxy, id, &nom),
        }
    }

    /// Eteint une extension Chrome : son dossier part dans les desactivees (ce qui fait foi au
    /// demarrage suivant) et le moteur l'eteint tout de suite, en gardant ses donnees. Son
    /// epinglage est garde : il reviendra a la reactivation, comme dans Chrome.
    pub(super) fn desactiver_chrome(&mut self, id: &str) {
        // Le nom se lit AVANT le deplacement : apres, le dossier n'est plus parmi les actives.
        let nom = self.nom_extension_chrome(id);
        self.noms_en_attente.insert(id.to_string(), nom);
        let dossiers = self.dossiers_extensions_chrome();
        match extensions_chrome::desactiver(&dossiers, id) {
            Ok(()) => {
                crate::sans_echec::oublier_activation(self.profil.racine(), id);
                self.fermer_panneau_si_extension(id);
                // En mode sans échec, le moteur tourne sans extensions : le dossier déplacé suffit,
                // le moteur ne la chargera plus au prochain démarrage.
                if crate::sans_echec::actif().is_none() {
                    self.operer_moteur(id, OperationMoteur::Eteindre);
                    self.recharger_dans_cloisons(id);
                }
            }
            Err(e) => self.signaler(&format!("Désactivation impossible : {e}")),
        }
        self.invalider_extensions_chrome();
        self.pousser_etat();
    }

    pub(super) fn reactiver_chrome(&mut self, id: &str) {
        let dossiers = self.dossiers_extensions_chrome();
        match extensions_chrome::reactiver(&dossiers, id) {
            Ok(()) => {
                self.invalider_extensions_chrome();
                if crate::sans_echec::actif().is_none() {
                    // Si Trame plante juste après, le mode sans échec la nommera.
                    let nom = self.nom_extension_chrome(id);
                    crate::sans_echec::noter_activation(self.profil.racine(), id, &nom);
                    self.operer_moteur(id, OperationMoteur::Allumer);
                    self.recharger_dans_cloisons(id);
                }
            }
            Err(e) => self.signaler(&format!("Réactivation impossible : {e}")),
        }
        self.invalider_extensions_chrome();
        self.pousser_etat();
    }
}
