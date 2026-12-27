//! Commandes, raccourcis, zoom, pages internes, panneau de droite.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    /// Verifie que les surfaces ont bien demarre (une seule fois, en journal).
    pub(super) fn verifier_surfaces(&mut self) {
        let Some(w) = self.rail.as_ref() else { return };
        let js = r#"JSON.stringify({amorce: typeof window.__trame_amorce, ipc: typeof window.ipc, trame: typeof window.trame})"#;
        let proxy = self.proxy.clone();
        let _ = w.evaluate_script_with_callback(js, move |v| {
            let _ = proxy.send_event(UserEvent::Log(format!("interface : {v}")));
        });
    }

    /// Le message vient-il d'une page de Trame ? On juge sur l'adresse que WebView2 donne pour le
    /// document emetteur (`origine`) : l'adresse memorisee de l'onglet suit la navigation avec un
    /// temps de retard. Sans origine (jamais vu), repli sur elle. Les surfaces de Trame aussi : le
    /// panneau de droite montre des extensions, qui commandaient tout Trame (2026-12-23).
    pub(super) fn source_interne(&self, source: Source, origine: &str) -> bool {
        match source {
            Source::Onglet(id) if origine.is_empty() => self.trouver(id).map(|o| o.interne()).unwrap_or(false),
            Source::Apercu => false,
            // Sans origine : Trame qui rejoue ses propres messages (`traiter_json`, `TRAME_IPC`).
            Source::Rail | Source::Barre if origine.is_empty() => true,
            _ => page_de_trame(origine),
        }
    }

    pub(super) fn ouvrir_action(&mut self, action: &Value) {
        match action["type"].as_str().unwrap_or("") {
            "onglet" => {
                if let Some(id) = action["id"].as_u64() {
                    self.activer(id as TabId);
                }
            }
            "fil" => {
                if let Some(fil) = action["id"].as_u64() {
                    let cible = self
                        .session
                        .onglets
                        .iter()
                        .filter(|o| o.fil == fil as ThreadId)
                        .max_by(|a, b| {
                            a.vitalite
                                .partial_cmp(&b.vitalite)
                                .unwrap_or(Ordering::Equal)
                        })
                        .map(|o| o.id);
                    if let Some(id) = cible {
                        self.activer(id);
                    }
                }
            }
            "historique" | "favori" | "lecture" => {
                if let Some(url) = action["url"].as_str() {
                    self.naviguer_actif(url);
                }
            }
            "navigation" => {
                if let Some(url) = action["url"].as_str() {
                    self.naviguer_actif(url);
                }
            }
            // Une fiche de la Notice proposee par la Couture (Entree) ; son bouton « Faire »
            // envoie directement la commande.
            "aide" => {
                let chapitre = action["chapitre"].as_str().unwrap_or("").to_string();
                self.ouvrir_aide(&chapitre);
            }
            "commande" => {
                if let Some(id) = action["id"].as_str() {
                    self.commande(id);
                }
            }
            _ => {}
        }
    }

    /// Pose une extension de départ dans le profil (`extensions::creer_gabarit`), la charge,
    /// ouvre son dossier pour la modifier et la page d'exemple où elle agit.
    pub(super) fn creer_extension(&mut self) {
        let dossier = self.profil.dossier_extensions();
        match extensions::creer_gabarit(&dossier) {
            Ok(id) => {
                self.extensions = extensions::charger(&dossier);
                self.appliquer_etat_extensions();
                let nom = self
                    .extensions
                    .iter()
                    .find(|e| e.id == id)
                    .map(|e| e.manifeste.name.clone())
                    .unwrap_or_else(|| id.clone());
                // Sonde des bancs : pas d'Explorateur qui vole le focus.
                if std::env::var_os("TRAME_CACHEE").is_none() {
                    let _ = std::process::Command::new("explorer").arg(dossier.join(&id)).spawn();
                }
                self.ouvrir_onglet(extensions::SITE_GABARIT.to_string(), Declencheur::Saisie, None);
                self.signaler(&format!(
                    "« {nom} » créée : son dossier est ouvert, et example.com montre ce qu'elle fait."
                ));
                self.pousser_etat();
            }
            Err(e) => {
                alerte!("creer une extension : {e}");
                self.signaler(&format!("Impossible de créer l'extension : {e}"));
            }
        }
    }

    pub(super) fn commande(&mut self, id: &str) {
        match id {
            "nouvel-onglet" => {
                // Meme regle que la touche et le « + » : le nouvel onglet rejoint le groupe de
                // l'onglet affiche, il ne fabrique pas un groupe de plus.
                let fil = self.fil_affiche();
                self.ouvrir_onglet_dans(
                    urls::NOUVEL_ONGLET.to_string(),
                    Declencheur::NouvelOnglet,
                    None,
                    fil,
                );
            }
            "fermer-onglet" => {
                if let Some(id) = self.actif {
                    self.fermer_onglet(id);
                }
            }
            "rouvrir" => self.rouvrir_ferme(),
            "prive" => self.ouvrir_prive(),
            "aide" => {
                let chapitre = self.chapitre_contexte();
                self.ouvrir_aide(chapitre);
            }
            "raccourcis" => self.afficher_calque_raccourcis(),
            "couture" => self.raccourci("couture"),
            "filtrer-rail" => self.raccourci("filtrerRail"),
            "favoris" => self.volet_favoris(Some(true)),
            "reparer" => self.reparer_trame(),
            "rapport" => self.rapport_pour_claude(),
            // Cote a cote avec l'onglet regarde juste avant (« Essayer » de la Notice, astuce).
            "cote" => {
                if let Some(actif) = self.actif {
                    self.cote_avec(actif, None);
                }
            }
            "reglages" => self.ouvrir_reglages(),
            "telechargements" => self.ouvrir_page_interne(PAGE_TELECHARGEMENTS),
            "historique" => self.ouvrir_page_interne(PAGE_HISTORIQUE),
            "nouveautes" => self.ouvrir_page_interne(PAGE_NOUVEAUTES),
            "zap" => self.basculer_zap(),
            "trame" => self.basculer_trame(),
            "veille" => {
                let ids: Vec<TabId> = self
                    .session
                    .onglets
                    .iter()
                    .filter(|o| o.eveille && Some(o.id) != self.actif)
                    .map(|o| o.id)
                    .collect();
                let mut n = 0;
                for id in ids {
                    if self.endormir(id) {
                        n += 1;
                    }
                }
                self.signaler(&format!("{n} onglet(s) en veille."));
                self.pousser_etat();
            }
            "capsule" => {
                if let Some(fil) = self.actif.and_then(|id| self.trouver(id)).map(|o| o.fil) {
                    self.sceller_fil(fil);
                }
            }
            "capsules" => {
                let dossier = self.profil.dossier_capsules();
                let _ = std::process::Command::new("explorer").arg(&dossier).spawn();
                self.signaler(&format!("Capsules : {}", dossier.display()));
            }
            "extensions" => {
                self.extensions = extensions::charger(&self.profil.dossier_extensions());
                self.appliquer_etat_extensions();
                self.signaler(&format!("{} extension(s).", self.extensions.len()));
                self.pousser_etat();
            }
            // « Créer une extension » (Notice, Réglages → Extensions → Trame).
            "creer-extension" => self.creer_extension(),
            "rail" => {
                self.rail_replie = !self.rail_replie;
                self.appliquer_geometrie();
                self.pousser_etat();
            }
            "devtools" => {
                let _ = self.traiter_json(json!({"m": "devtools"}));
            }
            "anchrer" => {
                let _ = self.traiter_json(json!({"m": "ancrer", "actif": true}));
            }
            "alire" => {
                let _ = self.traiter_json(json!({"m": "alire", "actif": true}));
            }
            "vider-historique" => {
                let _ = self.traiter_json(json!({"m": "historiqueVider"}));
            }
            _ => {}
        }
    }

    /// Rejoue une commande JSON comme si elle venait de l'interface.
    pub(super) fn traiter_json(&mut self, v: Value) -> Option<()> {
        self.traiter_ipc(Source::Rail, &v.to_string(), "");
        Some(())
    }

    /// Zoom du texte et de la page, par onglet.
    ///
    /// `WebView2::SetZoomFactor` existe et wry l'expose : inutile de bricoler un `zoom` CSS,
    /// qui casserait la mise en page des sites. Le facteur est garde **par onglet** (relire
    /// une page de documentation grossie ne doit pas grossir la banque en ligne).
    pub(super) fn zoom_pas(&mut self, sens: i32) {
        let Some(id) = self.actif else { return };
        self.zoom_manuel.insert(id, None);
        self.ajustements.remove(&id);
        let actuel = *self.zooms.get(&id).unwrap_or(&1.0);
        let suivant = zoom_suivant(actuel, sens);
        self.appliquer_zoom(id, suivant);
    }

    pub(super) fn zoom_reinitialiser(&mut self) {
        if let Some(id) = self.actif {
            self.zoom_manuel.insert(id, None);
            self.ajustements.remove(&id);
            self.appliquer_zoom(id, 1.0);
        }
    }

    pub(super) fn appliquer_zoom(&mut self, id: TabId, facteur: f64) {
        let facteur = zoom_borne(facteur);
        if (facteur - 1.0).abs() < 0.001 {
            self.zooms.remove(&id);
        } else {
            self.zooms.insert(id, facteur);
        }
        if let Some(w) = self.webviews.get(&id) {
            if let Err(e) = w.zoom(facteur) {
                alerte!("zoom impossible : {e}");
                return;
            }
        }
        info!("zoom onglet {id} : {} %", (facteur * 100.0).round());
        self.signaler(&format!("Zoom : {} %", (facteur * 100.0).round()));
    }

    /// Barre de recherche dans la page (Ctrl+F) : injectee dans l'onglet actif.
    ///
    /// Le code vit dans `ui/recherche.js`, embarque a la compilation pour ne pas dependre du
    /// dossier `ui/` au moment du raccourci. Il ne s'installe que sur une vraie page web :
    /// l'injecter dans l'accueil ou dans une popup d'extension n'aurait aucun sens.
    pub(super) fn chercher_dans_page(&mut self) {
        let Some(id) = self.actif else { return };
        let Some(onglet) = self.trouver(id) else { return };
        if onglet.interne() || onglet.url.starts_with("chrome-extension:") {
            self.signaler("La recherche dans la page s'applique aux pages web.");
            return;
        }
        if self.vue_trame {
            return;
        }
        let recherche = crate::teinte::injecter(RECHERCHE_PAGE, &self.palette());
        let Some(w) = self.webviews.get(&id) else {
            self.signaler("Cet onglet est en veille : un clic le réveille d'abord.");
            return;
        };
        if let Err(e) = w.evaluate_script(&recherche) {
            alerte!("recherche dans la page impossible : {e}");
            return;
        }
        if let Some(w) = self.webviews.get(&id) {
            let _ = w.focus();
        }
    }

    pub(super) fn raccourci(&mut self, action: &str) {
        match action {
            "nouvelOnglet" => {
                // Ctrl+T : le nouvel onglet rejoint le groupe de l'onglet affiche (meme regle que
                // le « + » et la commande de la Couture).
                let fil = self.fil_affiche();
                self.ouvrir_onglet_dans(
                    urls::NOUVEL_ONGLET.to_string(),
                    Declencheur::NouvelOnglet,
                    None,
                    fil,
                );
            }
            "fermerOnglet" => {
                if let Some(id) = self.actif {
                    // Un épinglé ne part pas sur un Ctrl+W de réflexe : on le désépingle d'abord.
                    if self.trouver(id).map(|o| o.epingle).unwrap_or(false) {
                        self.signaler("Onglet épinglé : clic droit → « Désépingler » pour pouvoir le fermer.");
                    } else {
                        self.fermer_onglet(id);
                    }
                }
            }
            "reouverture" => self.rouvrir_ferme(),
            // F1 : la Notice, sur la fiche de ce qu'on regarde. Ctrl+/ : le calque des raccourcis.
            "aide" => self.commande("aide"),
            "raccourcisCalque" => self.afficher_calque_raccourcis(),
            // Navigation privee (Ctrl+Maj+N) : un fil a part, profil jetable.
            "prive" => self.ouvrir_prive(),
            "zoomPlus" => self.zoom_pas(1),
            "zoomMoins" => self.zoom_pas(-1),
            "zoomZero" => self.zoom_reinitialiser(),
            "chercherPage" => self.chercher_dans_page(),
            "favori" => self.favori_de_la_page(),
            "imprimer" => self.imprimer(),
            "recharger" => {
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    let _ = w.reload();
                }
            }
            // Ctrl+F5, Ctrl+Maj+R : retelecharger la page, images comprises.
            "rechargerSansCache" => {
                let _ = self.traiter_json(json!({"m": "rechargerSansCache"}));
            }
            "arret" => {
                // Pas d'API d'arret propre dans wry : on recharge la page courante, ce qui
                // interrompt un chargement en cours sans perdre l'onglet.
                if let Some(o) = self.actif.and_then(|id| self.trouver(id)) {
                    if o.chargement {
                        let url = o.url.clone();
                        if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                            let _ = charger(w, &url);
                        }
                    }
                }
            }
            "couture" => {
                if let Some(w) = &self.barre {
                    let _ = w.evaluate_script("window.trame && window.trame.focusCouture()");
                    let _ = w.focus();
                }
            }
            "trame" => self.basculer_trame(),
            "rail" => {
                self.rail_replie = !self.rail_replie;
                self.appliquer_geometrie();
                self.pousser_etat();
            }
            // Ctrl+Maj+O : le volet des favoris (comme le gestionnaire de favoris de Chrome).
            "favorisVolet" => self.volet_favoris(None),
            // Ctrl+Maj+F : le curseur dans le filtre du rail (déplié d'abord s'il était replié).
            "filtrerRail" => {
                if self.rail_replie {
                    self.rail_replie = false;
                    self.appliquer_geometrie();
                    self.pousser_etat();
                }
                if let Some(w) = &self.rail {
                    let _ = w.focus();
                    let _ = w.evaluate_script("window.trame && window.trame.focusFiltre && window.trame.focusFiltre()");
                }
            }
            "devtools" => {
                #[cfg(debug_assertions)]
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    w.open_devtools();
                }
            }
            "reglages" => self.ouvrir_reglages(),
            "telechargements" => self.ouvrir_page_interne(PAGE_TELECHARGEMENTS),
            "historique" => self.ouvrir_page_interne(PAGE_HISTORIQUE),
            "nouveautes" => self.ouvrir_page_interne(PAGE_NOUVEAUTES),
            "ongletSuivant" | "ongletPrecedent" => {
                let ids: Vec<TabId> = self.session.onglets.iter().map(|o| o.id).collect();
                if ids.len() < 2 {
                    return;
                }
                let courant = self
                    .actif
                    .and_then(|id| ids.iter().position(|x| *x == id))
                    .unwrap_or(0);
                let suivant = if action == "ongletSuivant" {
                    (courant + 1) % ids.len()
                } else {
                    (courant + ids.len() - 1) % ids.len()
                };
                self.activer(ids[suivant]);
            }
            autre => {
                if let Some(n) = autre.strip_prefix("onglet:") {
                    if let Ok(index) = n.parse::<usize>() {
                        if let Some(id) = self.session.onglets.get(index.saturating_sub(1)).map(|o| o.id) {
                            self.activer(id);
                        }
                    }
                }
            }
        }
    }

    /// Relance Trame : un nouveau processus attend la fin de celui-ci, qui se ferme proprement
    /// (session écrite, onglets qui reviennent).
    pub(super) fn redemarrer_trame(&mut self) {
        match crate::chien_de_garde::preparer_relance() {
            Ok(()) => {
                info!(
                    "redemarrage demande : nouveau Trame lance, ce processus ({}) s'arrete",
                    std::process::id()
                );
                self.quitter = true;
            }
            Err(e) => {
                alerte!("redemarrage impossible : {e}");
                self.signaler(&format!("Redémarrage impossible : {e}"));
            }
        }
        self.pousser_etat();
    }

    /// Ouvre la page de reglages : dans l'onglet courant s'il est deja interne, sinon
    /// dans un nouvel onglet — comme le fait un navigateur pour ses pages internes.
    pub(super) fn ouvrir_reglages(&mut self) {
        self.ouvrir_reglages_sur(None);
    }

    /// Ouvre les réglages, éventuellement **sur une rubrique** : la page lit son `#ancre`
    /// (`reglages.html#confidentialite`). La pastille VPN de la barre s'en sert.
    pub(super) fn ouvrir_reglages_sur(&mut self, rubrique: Option<&str>) {
        let page = match rubrique.filter(|r| !r.is_empty()) {
            Some(r) => format!("{PAGE_REGLAGES}#{r}"),
            None => PAGE_REGLAGES.to_string(),
        };
        self.ouvrir_page_interne(&page);
    }

    /// Ouvre une page interne : dans l'onglet affiche s'il est deja une page interne, sinon dans
    /// un nouvel onglet. Si un onglet montre deja cette page, on y va simplement.
    pub(super) fn ouvrir_page_interne(&mut self, page: &str) {
        if let Some(id) = self.session.onglets.iter().find(|o| o.url == page).map(|o| o.id) {
            self.activer(id);
            return;
        }
        let deja_interne = self
            .actif
            .and_then(|id| self.trouver(id))
            .map(|o| o.interne())
            .unwrap_or(false);
        info!("page interne {page} : onglet actif {:?}, {}", self.actif, if deja_interne { "navigation sur place" } else { "nouvel onglet" });
        if deja_interne {
            self.naviguer_actif(page);
        } else {
            self.ouvrir_onglet(page.to_string(), Declencheur::NouvelOnglet, None);
        }
    }

    /// Cree le panneau de droite. `ouvrir_sur` : la page a charger d'emblee (la popup d'une
    /// extension) ; sans elle, le panneau des regles du zappeur.
    pub(super) fn creer_vue_zap(&mut self, profil: Option<String>, ouvrir_sur: Option<&str>) -> Option<WebView> {
        let racine_handler = self.racine_ui();
        let geo = self.geometrie_courante();
        let proxy = self.proxy.clone();
        let p_fenetre = self.proxy.clone();
        let garde = self.garde_navigation(None);
        let mut contexte = verrou_contexte();
        let builder = self.habiller(WebViewBuilder::new_with_web_context(&mut contexte));
        let builder = match profil {
            Some(p) => {
                use wry::WebViewBuilderExtWindows;
                builder.with_profile_name(p)
            }
            None => builder,
        };
        let resultat = builder
            .with_url(ouvrir_sur.unwrap_or("trame://localhost/zap.html"))
            // Le panneau n'est pas une fenetre de navigateur : une page qui s'y ferme
            // elle-meme ne doit pas emporter la webview (voir SANS_FERMETURE).
            .with_initialization_script(SANS_FERMETURE)
            .with_initialization_script(ONGLET_EXTENSION_JS)
            .with_bounds(geo.zap)
            .with_background_color(self.couleur_fond())
            .with_visible(false)
            .with_focused(false)
            .with_navigation_handler(garde)
            // Une popup d'extension ouverte ici peut demander `window.open` : sans ce
            // gestionnaire, WebView2 laisse la demande filer et la webview finit sur une page
            // interne morte. On la refuse, et on ouvre l'adresse dans un onglet.
            .with_new_window_req_handler(move |url, f| {
                if fenetre_extension(&url, f.size.is_some()) || fenetre_de_page(&url, f.size.is_some()) {
                    return NewWindowResponse::Allow;
                }
                let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre {
                    onglet: 0,
                    url,
                });
                NewWindowResponse::Deny
            })
            .with_custom_protocol("trame".to_string(), move |_id, req| {
                protocol::repondre(&racine_handler, &req.uri().to_string())
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::Ipc {
                    source: Source::Zap,
                    corps: req.body().clone(),
                    origine: req.uri().to_string(),
                });
            })
            .build_as_child(&self.window);
        match resultat {
            Ok(w) => Some(w),
            Err(e) => {
                alerte!("panneau des regles : creation impossible ({e})");
                None
            }
        }
    }
}
