//! Fils cloisonnés et stockage des extensions.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- fils cloisonnes

    pub(super) fn cloison_du_fil(&self, fil: ThreadId) -> Option<Cloison> {
        let trouve = self.session.fils.iter().find(|f| f.id == fil);
        // Un fil prive a TOUJOURS son propre profil : c'est ce qui isole ses connexions de
        // celles du navigateur, et ce qui permet de tout effacer a la fermeture.
        if trouve.map(|f| f.prive).unwrap_or(false) {
            return Some(Cloison {
                profil: format!("prive-{fil}"),
                extensions: Vec::new(),
            });
        }
        trouve.and_then(|f| f.cloison.clone())
    }

    /// Dossier d'une extension Chrome installee, active ou non dans le profil principal : une
    /// cloison peut utiliser une extension qu'on a coupee partout ailleurs.
    pub(super) fn dossier_extension(&self, id: &str) -> Option<PathBuf> {
        let dossiers = self.dossiers_extensions_chrome();
        [dossiers.active.join(id), dossiers.desactivees().join(id)]
            .into_iter()
            .find(|d| d.join("manifest.json").is_file())
    }

    pub(super) fn gerees(&self, ids: &[String]) -> Vec<crate::moteur_ext::Geree> {
        ids.iter()
            .filter_map(|id| {
                Some(crate::moteur_ext::Geree {
                    id: id.clone(),
                    nom: self.nom_extension_chrome(id),
                    dossier: self.dossier_extension(id)?,
                })
            })
            .collect()
    }

    /// Aligne le profil d'une cloison sur ses extensions, a travers une webview de ce profil.
    pub(super) fn aligner_cloison_sur(&self, webview: &WebView, cloison: &Cloison) {
        let toutes: Vec<String> = self
            .liste_extensions_chrome()
            .iter()
            .filter_map(|e| e["id"].as_str().map(|s| s.to_string()))
            .collect();
        crate::moteur_ext::reconcilier(
            webview,
            self.proxy.clone(),
            &cloison.profil,
            self.gerees(&cloison.extensions),
            self.gerees(&toutes),
        );
    }

    /// Une webview vivante du profil d'un fil cloisonne (onglet reveille, ou panneau droit).
    pub(super) fn webview_de_cloison(&self, fil: ThreadId) -> Option<&WebView> {
        let cloison = self.cloison_du_fil(fil)?;
        let onglet = self
            .session
            .onglets
            .iter()
            .filter(|o| o.fil == fil)
            .find_map(|o| self.webviews.get(&o.id));
        onglet.or_else(|| {
            (self.zap_profil.as_deref() == Some(cloison.profil.as_str()))
                .then_some(self.zap.as_ref())
                .flatten()
        })
    }

    pub(super) fn aligner_cloison(&self, fil: ThreadId) {
        if let (Some(cloison), Some(w)) = (self.cloison_du_fil(fil), self.webview_de_cloison(fil)) {
            self.aligner_cloison_sur(w, &cloison);
        }
    }

    /// Recree les webviews d'un fil (changement de profil) : les onglets caches s'endorment, ils
    /// se rouvriront dans le bon profil au clic ; l'onglet affiche est rouvert tout de suite.
    pub(super) fn recreer_webviews_du_fil(&mut self, fil: ThreadId) {
        let ids: Vec<TabId> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.fil == fil && self.webviews.contains_key(&o.id))
            .map(|o| o.id)
            .collect();
        for id in &ids {
            self.detruire_webview(*id);
            if let Some(o) = self.onglet_mut(*id) {
                o.eveille = false;
                o.chargement = false;
            }
        }
        if self.zap_profil.is_some() {
            self.fermer_panneau_droit();
            self.zap = None;
            self.zap_profil = None;
        }
        if let Some(actif) = self.actif.filter(|a| ids.contains(a)) {
            self.reveiller(actif);
            if let Some(w) = self.webviews.get(&actif) {
                let _ = w.set_visible(!self.vue_trame);
            }
        }
    }

    pub(super) fn cloisonner_fil(&mut self, fil: ThreadId, cloisonner: bool) {
        let Some(f) = self.session.fils.iter_mut().find(|f| f.id == fil) else { return };
        if f.cloison.is_some() == cloisonner {
            return;
        }
        f.cloison = cloisonner.then(|| Cloison::pour_fil(fil));
        let nom = f.nom.clone();
        info!(
            "fil {fil} ({nom}) : {}",
            if cloisonner { "cloisonne" } else { "decloisonne" }
        );
        self.recreer_webviews_du_fil(fil);
        self.marquer_modifie();
        self.sauver();
        self.signaler(&if cloisonner {
            format!("« {nom} » est cloisonné : connexions et extensions à part. Choisissez ses extensions dans le puzzle.")
        } else {
            format!("« {nom} » rejoint le profil principal. Ses connexions de cloison sont gardées pour un prochain cloisonnement.")
        });
        self.pousser_etat();
    }

    /// Le dossier d'une extension vient de changer de place (coupee ou rallumee dans le profil
    /// principal) : les cloisons vivantes qui l'utilisent la rechargent depuis son nouveau
    /// chemin — couper une extension « partout ailleurs » ne la casse pas dans sa cloison.
    pub(super) fn recharger_dans_cloisons(&self, id: &str) {
        let Some(dossier) = self.dossier_extension(id) else { return };
        for f in &self.session.fils {
            let Some(c) = &f.cloison else { continue };
            if !c.extensions.iter().any(|e| e == id) {
                continue;
            }
            if let Some(w) = self.webview_de_cloison(f.id) {
                info!("cloison {} : {id} rechargee depuis {}", c.profil, dossier.display());
                crate::moteur_ext::ajouter(w, self.proxy.clone(), &dossier, id);
            }
        }
    }

    /// Ajoute ou retire une extension d'une cloison, tout de suite.
    pub(super) fn cloison_extension(&mut self, fil: ThreadId, id: &str, active: bool) {
        let Some(c) = self
            .session
            .fils
            .iter_mut()
            .find(|f| f.id == fil)
            .and_then(|f| f.cloison.as_mut())
        else {
            return;
        };
        c.extensions.retain(|e| e != id);
        if active {
            c.extensions.push(id.to_string());
        }
        let nom = self.nom_extension_chrome(id);
        info!("cloison du fil {fil} : {id} {}", if active { "ajoutee" } else { "retiree" });
        self.marquer_modifie();
        self.sauver();
        if self.webview_de_cloison(fil).is_some() {
            self.aligner_cloison(fil);
        }
        self.signaler(&format!(
            "« {nom} » {} ce fil.",
            if active { "est active dans" } else { "est retirée de" }
        ));
        self.pousser_etat();
    }

    pub(super) fn interroger_moteur(&self) {
        if let Some(barre) = self.barre.as_ref() {
            crate::moteur_ext::lister(barre, self.proxy.clone());
        }
    }

    /// Nom lisible d'une extension Chrome installee (le manifeste localise, pas l'identifiant).
    pub(super) fn nom_extension_chrome(&self, id: &str) -> String {
        if let Some(nom) = self.noms_en_attente.get(id) {
            return nom.clone();
        }
        self.liste_extensions_chrome()
            .iter()
            .find(|e| e["id"] == id)
            .and_then(|e| e["nom"].as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| id.to_string())
    }

    /// Le moteur a repondu a une operation.
    pub(super) fn bilan_moteur(&mut self, bilan: crate::moteur_ext::Bilan) {
        use crate::moteur_ext::Action;
        let nom = self.nom_extension_chrome(&bilan.id);
        self.noms_en_attente.remove(&bilan.id);
        if !bilan.reussi {
            alerte!(
                "moteur d'extensions : {:?} de {} refuse ({})",
                bilan.action,
                bilan.id,
                bilan.detail
            );
            self.signaler(&format!(
                "« {nom} » : le moteur a refusé ({}). Le changement prendra effet au redémarrage.",
                bilan.detail
            ));
            self.interroger_moteur();
            return;
        }
        info!("moteur d'extensions : {:?} de {} fait", bilan.action, bilan.id);
        // Ajout de demarrage (extension deja installee, absente du moteur) : sans bruit. Seuls
        // les AJOUTS sont concernes : une extinction ou un rallumage suivent leur cours normal.
        if bilan.action == Action::Ajout
            && (self.ajouts_silencieux.remove(&bilan.id) | self.ajouts_silencieux.remove(&bilan.detail))
        {
            self.interroger_moteur();
            self.pousser_etat();
            return;
        }
        // Le moteur peut nommer l'extension autrement que le dossier (cle absente) : on le dit.
        if bilan.action == Action::Ajout && !self.extensions_chrome.join(&bilan.id).is_dir() {
            alerte!(
                "moteur d'extensions : identifiant attribue {} sans dossier du meme nom",
                bilan.id
            );
        }
        let rechargee = self.recharger_page_active();
        let suite = if rechargee { " — page rechargée" } else { "" };
        let message = match bilan.action {
            Action::Ajout => {
                let epinglee = self.reglages.extensions_epinglees.iter().any(|e| e == &bilan.id);
                if epinglee {
                    format!("« {nom} » est installée et active{suite}.")
                } else {
                    format!("« {nom} » est installée et active{suite}. Épinglez-la depuis le menu des extensions.")
                }
            }
            Action::Allumage => format!("« {nom} » activée{suite}."),
            Action::Extinction => format!("« {nom} » désactivée{suite}."),
            Action::Retrait => format!("« {nom} » retirée — son dossier est gardé dans les archives{suite}."),
        };
        self.signaler(&message);
        self.interroger_moteur();
        self.pousser_etat();
        if bilan.action == Action::Extinction {
            if let Some((id, 1)) = self.sonde_chrome.clone() {
                if id == bilan.id {
                    self.sonde_chrome = Some((id.clone(), 2));
                    self.reactiver_chrome(&id);
                }
            }
        }
    }

    /// Recharge l'onglet actif s'il affiche une page web : un script de contenu ne s'injecte
    /// qu'au chargement, c'est ce qui rend un changement d'extension visible tout de suite.
    /// Une page interne de Trame (reglages, accueil) n'en a pas besoin. Rend `true` si un
    /// rechargement a eu lieu.
    pub(super) fn recharger_page_active(&mut self) -> bool {
        let Some(id) = self.actif else { return false };
        let web = self
            .trouver(id)
            .map(|o| o.url.starts_with("http://") || o.url.starts_with("https://"))
            .unwrap_or(false);
        if !web || !self.webviews.contains_key(&id) {
            return false;
        }
        // Un onglet encore en train de charger (ou dont la premiere navigation n'a pas abouti)
        // ne se recharge pas tout de suite : constate le 2026-11-21, un `reload` lance avant
        // la premiere navigation laissait la page vide. On recharge a la fin du chargement.
        let charge = self.trouver(id).map(|o| o.chargement).unwrap_or(false);
        if charge || self.premier_chargement.contains_key(&id) {
            info!("onglet {id} : rechargement differe a la fin du chargement");
            self.recharger_apres_chargement.insert(id);
            return true;
        }
        info!("onglet {id} recharge apres un changement d'extension");
        self.recharger_onglet(id);
        true
    }

    /// La liste des extensions Chrome du disque, gardee en cache : la calculer parcourt chaque
    /// dossier (poids sur le disque), et l'etat est pousse plusieurs fois par seconde.
    pub(super) fn liste_extensions_chrome(&self) -> Vec<Value> {
        if let Some(liste) = self.cache_extensions_chrome.borrow().as_ref() {
            return liste.clone();
        }
        let liste = extensions_chrome::lister(&self.dossiers_extensions_chrome());
        *self.cache_extensions_chrome.borrow_mut() = Some(liste.clone());
        liste
    }

    pub(super) fn invalider_extensions_chrome(&self) {
        *self.cache_extensions_chrome.borrow_mut() = None;
    }

    /// Retire une extension des epingles (desinstallee, ou coupee).
    pub(super) fn deplier_extension_epinglee(&mut self, id: &str) {
        let avant = self.reglages.extensions_epinglees.len();
        self.reglages.extensions_epinglees.retain(|e| e != id);
        if self.reglages.extensions_epinglees.len() != avant {
            self.profil.sauver_reglages(&self.reglages);
        }
        if self.panneau_extension.as_deref() == Some(id) {
            self.fermer_panneau_droit();
        }
    }

    pub(super) fn fermer_panneau_si_extension(&mut self, id: &str) {
        if self.panneau_extension.as_deref() == Some(id) {
            self.fermer_panneau_droit();
        }
    }

    /// Ouvre la popup d'une extension epinglee dans le panneau de droite.
    pub(super) fn ouvrir_popup_extension(&mut self, id: &str) {
        let dossier = self
            .dossier_extension(id)
            .unwrap_or_else(|| self.extensions_chrome.join(id));
        // Dans un fil cloisonne, l'extension vit dans le profil de la cloison : le panneau doit
        // y etre aussi, sinon sa fenetre d'action n'existe pas (ou c'est celle d'une autre
        // connexion). Le panneau est recree quand le profil change.
        let fil = self.actif.and_then(|a| self.trouver(a)).map(|o| o.fil);
        let profil = fil
            .and_then(|f| self.cloison_du_fil(f))
            .filter(|c| c.extensions.iter().any(|e| e == id))
            .map(|c| c.profil);
        if self.zap.is_some() && self.zap_profil != profil {
            if let Some(w) = &self.zap {
                let _ = w.set_visible(false);
            }
            self.zap = None;
        }
        if self.zap.is_none() {
            let panneau = self.creer_vue_zap(profil.clone(), None);
            self.zap = panneau;
            self.zap_profil = profil.clone();
            // Un panneau neuf dans une cloison : on y aligne les extensions avant d'ouvrir.
            if let (Some(f), Some(w), Some(_)) = (fil, self.zap.as_ref(), profil.as_ref()) {
                if let Some(c) = self.cloison_du_fil(f) {
                    self.aligner_cloison_sur(w, &c);
                }
            }
        }
        let Ok(texte) = std::fs::read_to_string(dossier.join("manifest.json")) else {
            self.signaler("Extension introuvable.");
            return;
        };
        let Ok(manifeste) = serde_json::from_str::<Value>(&texte) else {
            self.signaler("Manifeste illisible.");
            return;
        };
        let page = manifeste["action"]["default_popup"]
            .as_str()
            .or_else(|| manifeste["browser_action"]["default_popup"].as_str())
            .map(|s| s.trim_start_matches('/').to_string());
        let Some(page) = page else {
            if manifeste["action"].is_object() || manifeste["browser_action"].is_object() {
                self.clic_action_extension(id, &dossier);
            } else {
                self.signaler("Cette extension n'a pas de fenêtre d'action.");
            }
            return;
        };
        let url = format!("chrome-extension://{id}/{page}");
        if let Err(e) = self.naviguer_panneau(&url, profil.as_deref()) {
            alerte!("popup d'extension : {e}");
            self.signaler("Impossible d'ouvrir l'interface de l'extension.");
            return;
        }
        self.panneau_extension = Some(id.to_string());
        self.zap_montre_extension = true;
        // Taille d'attente : celle d'une fenetre d'action de Chrome (400 x 600, plafond 800 x 600).
        // SANS elle, le panneau naissait a 1 px de large, la page de l'extension ne pouvait pas se
        // dessiner (body 0 x 0), donc elle ne rapportait aucune taille, donc le panneau restait a
        // 120 x 80 : un cercle vicieux. Constat du 2026-12-13 sur Joko (v2.2.9), qui n'affiche
        // rien ; Bitwarden, lui, rapporte 330 x 600 et n'a jamais eu le probleme. La mesure faite
        // ensuite par le battement (`MESURE_POPUP`) remplace cette taille d'attente.
        self.popup_taille = Some((400.0, 600.0));
        self.zap_ouvert = true;
        self.appliquer_geometrie();
        if let Some(w) = &self.zap {
            let _ = w.set_visible(true);
            let _ = w.focus();
        }
        info!("panneau droit : popup de l'extension {id}");
        self.pousser_etat();
    }

    /// Dit a la fenetre d'extension lequel des onglets qu'elle voit est affiche
    /// (`ui/onglet-extension.js`). Rien si l'onglet affiche vit dans un autre profil que le
    /// panneau : un onglet prive ou cloisonne ne se devine pas depuis le profil principal.
    pub(super) fn repondre_onglet_actif(&self, v: &Value) {
        let Some(numero) = v["n"].as_u64() else { return };
        let choisi = self
            .actif
            .and_then(|a| self.trouver(a))
            .filter(|o| self.cloison_du_fil(o.fil).map(|c| c.profil) == self.zap_profil)
            .and_then(|o| {
                // L'adresse vivante de la webview : celle que Chromium donne a l'extension.
                let url = self.webviews.get(&o.id).and_then(|w| w.url().ok()).unwrap_or_else(|| o.url.clone());
                extensions_chrome::onglet_affiche(&v["onglets"], &url)
            });
        let id = choisi.map_or_else(|| "null".to_string(), |id| id.to_string());
        // Seule reponse faite a une extension (`dire_au_panneau` l'ecarterait) : un numero d'onglet.
        if let Some(w) = &self.zap {
            let _ = w.evaluate_script(&format!("window.__trameOngletActif && window.__trameOngletActif({numero}, {id})"));
        }
    }

    /// Navigue le panneau de droite, **en se mefiant de son etat**.
    ///
    /// Un panneau peut etre devenu inutilisable sans que Trame l'ait voulu. Cause mesuree le
    /// 2026-12-03 : wry branche `WindowCloseRequested` sur `DestroyWindow(hwnd)` (wry 0.57,
    /// `webview2/mod.rs`, `attach_handlers`), donc une page d'extension qui appelle
    /// `window.close()` — Bitwarden le fait, `popup/main.js` — detruit la fenetre conteneur de la
    /// webview ; le controleur WebView2 est mort et **tout `Navigate` ulterieur est refuse avec
    /// `ERROR_INVALID_STATE (0x8007139F)`**, jusqu'au redemarrage de Trame. C'est exactement le
    /// symptome signale (« Impossible d'ouvrir l'interface de l'extension », par intermittence).
    /// `SANS_FERMETURE` ferme cette porte ; ce refus-ci est le filet pour tout autre etat perdu :
    /// on jette le panneau et on en refait un, ouvert d'emblee sur la page demandee.
    pub(super) fn naviguer_panneau(&mut self, url: &str, profil: Option<&str>) -> Result<(), String> {
        if let Some(w) = self.zap.as_ref() {
            match charger(w, url) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    let etat = w.url().unwrap_or_default();
                    alerte!(
                        "panneau droit : navigation refusee ({e}) ; le panneau affichait {etat} — panneau recree"
                    );
                }
            }
        }
        // Le panneau est jete, quel que soit son etat : c'est ce qui rend le neuf utilisable.
        self.zap = None;
        self.panneau_extension = None;
        let Some(w) = self.creer_vue_zap(profil.map(str::to_string), Some(url)) else {
            return Err("le panneau n'a pas pu etre recree".into());
        };
        self.zap = Some(w);
        self.zap_profil = profil.map(str::to_string);
        info!("panneau droit : panneau recree sur {url}");
        Ok(())
    }

    /// Clic sur l'icone d'une extension sans fenetre d'action (Joko) : comme Chrome, on remet le
    /// clic a l'extension pour l'onglet actif. Le panneau (cache) charge la page relais, qui
    /// previent le service worker adapte (`extensions_chrome::ADAPTATEUR` v2).
    pub(super) fn clic_action_extension(&mut self, id: &str, dossier: &Path) {
        crate::extensions_chrome::adapter(dossier);
        let Some(adresse) = self.actif.and_then(|a| self.trouver(a)).map(|o| o.url.clone()) else {
            self.signaler("Aucun onglet actif pour cette extension.");
            return;
        };
        if self.zap_ouvert {
            self.fermer_panneau_droit();
        }
        let url = format!(
            "chrome-extension://{id}/{}?url={}&t={}",
            crate::extensions_chrome::PAGE_RELAIS_ACTION,
            percent_encoding::utf8_percent_encode(&adresse, percent_encoding::NON_ALPHANUMERIC),
            maintenant_ms()
        );
        if let Some(w) = &self.zap {
            let _ = w.set_visible(false);
            if let Err(e) = charger(w, &url) {
                alerte!("clic d'action de {id} : {e}");
                self.signaler("Impossible de transmettre le clic à l'extension.");
                return;
            }
        }
        self.noter_geste_extension(std::time::Duration::from_secs(10));
        info!("extension {id} : clic d'action transmis pour {}", urls::affichage_court(&adresse));
    }

    /// « Effacer les cookies de ce site » (menu de la page) : cookies du site entier, stockage
    /// de l'origine affichee, puis la page est rechargee (`cookies_effaces`).
    pub(super) fn effacer_cookies_site(&mut self, onglet: Option<TabId>) {
        let Some(id) = onglet.or(self.actif) else { return };
        let Some(o) = self.trouver(id).cloned() else { return };
        let Ok(u) = url::Url::parse(&o.url) else { return };
        if !matches!(u.scheme(), "http" | "https") {
            self.signaler("Les cookies ne concernent que les sites web.");
            return;
        }
        let site = o.domaine();
        let Some(w) = self.webviews.get(&id) else {
            self.signaler("Réveillez l'onglet d'abord : ses cookies s'effacent depuis la page.");
            return;
        };
        let origine = u.origin().ascii_serialization();
        let mut origines = vec![origine];
        for hote in [site.clone(), format!("www.{site}")] {
            let autre = format!("{}://{hote}", u.scheme());
            if !origines.contains(&autre) {
                origines.push(autre);
            }
        }
        info!("cookies : effacement demande pour {site} (onglet {id})");
        crate::moteur_ext::effacer_cookies_site(w, self.proxy.clone(), id, site, origines);
    }

    pub(super) fn cookies_effaces(&mut self, onglet: TabId, site: &str, nombre: usize, erreur: Option<String>) {
        if let Some(e) = erreur {
            alerte!("cookies de {site} : effacement refuse ({e})");
            self.signaler(&format!("Impossible d'effacer les cookies de {site}."));
            return;
        }
        info!("cookies : {nombre} cookie(s) de {site} effaces, stockage du site vide");
        self.signaler(&format!(
            "Cookies de {site} effacés ({nombre}) — page rechargée : le site redemandera votre choix."
        ));
        self.recharger_onglet(onglet);
    }

    pub(super) fn recharger_onglet(&mut self, id: TabId) {
        if let Some(w) = self.webviews.get(&id) {
            let _ = w.reload();
        }
    }

    /// Début d'un choix d'élément : la page se range à gauche du volet (voir `geometrie_courante`).
    pub(super) fn debut_choix_zap(&mut self, id: TabId) {
        self.choix_zap = Some(id);
        if self.zap_ouvert {
            self.appliquer_geometrie();
        }
    }

    /// Fin du choix (fait ou annulé) : la page reprend toute sa largeur, sous le volet.
    pub(super) fn fin_choix_zap(&mut self) {
        // Un guet annulé par Échap ne repasse pas par `zapChoisi` : on l'oublie ici (sinon le
        // panneau de droite ne se rangerait plus au clic dans la page).
        self.selection_guet = false;
        // Une vignette en cours de capture (`Page.captureScreenshot`) fige le moteur sur la taille
        // du début de la capture : rendre la largeur maintenant serait défait à la fin de la
        // capture (mesuré le 2026-12-09, la page restait étroite). On attend qu'elle revienne.
        if !self.zap_captures.is_empty() {
            self.choix_zap_fini = true;
            return;
        }
        if self.choix_zap.take().is_some() {
            self.appliquer_geometrie();
        }
    }

    pub(super) fn demarrer_selecteur(&mut self) {
        self.selection_guet = false;
        let Some(id) = self.actif else { return };
        let selecteur = crate::teinte::injecter(SELECTEUR_JS, &self.palette());
        self.eval_sur(Source::Onglet(id), &selecteur);
        self.debut_choix_zap(id);
        // Le clavier a la page : on vient de cliquer dans le panneau du zappeur, qui le gardait, et
        // Echap n'arrivait jamais au selecteur (la page restait figee). Meme fenetre : rien n'est
        // pris a une autre application.
        if let Some(w) = self.webviews.get(&id) {
            let _ = w.focus();
        }
        self.signaler("Cliquez l'élément à masquer — Échap annule.");
    }

    pub(super) fn basculer_trame(&mut self) {
        self.vue_trame = !self.vue_trame;
        if self.vue_trame && self.vue.is_none() {
            let nouvelle = self.creer_vue_trame();
            self.vue = nouvelle;
        }
        let geo = self.geometrie_courante();
        match (self.vue_trame, self.vue.as_ref()) {
            (true, Some(vue)) => {
                let _ = vue.set_bounds(geo.contenu);
                let _ = vue.set_visible(true);
                let _ = vue.focus();
                for w in self.webviews.values() {
                    crate::moteur_ext::regler_visible(w, false);
                }
            }
            (false, Some(vue)) => {
                let _ = vue.set_visible(false);
                let actif = self.actif;
                for (id, w) in self.webviews.iter() {
                    crate::moteur_ext::regler_visible(w, Some(*id) == actif);
                }
            }
            _ => {
                // La vue n'a pas pu etre creee : on ne ment pas sur l'etat.
                self.vue_trame = false;
            }
        }
        // De retour de la trame : les deux pages du cote a cote reprennent leur place.
        if !self.vue_trame && self.session.cote.is_some() {
            self.preparer_cote();
            self.appliquer_geometrie();
        }
        self.ajuster_memoire(maintenant_ms());
        self.pousser_etat();
    }

    // ---------------------------------------------------------------- stockage des extensions

    /// Un appel `chrome.storage.local` d'une extension Trame, depuis une page.
    ///
    /// Le stockage est cloisonne par site (`extensions::appel_stockage`) : le site est celui du
    /// document emetteur donne par WebView2, et l'extension doit s'appliquer a cette adresse.
    /// Une page qui se fait passer pour une extension ne lit donc que ce qui concerne son propre
    /// site (revue de securite du 2026-12-06).
    pub(super) fn extension_stockage(&mut self, source: Source, origine: &str, ext: &str, op: &str, payload: &Value) -> Value {
        let Source::Onglet(id) = source else { return Value::Null };
        let adresse = if origine.is_empty() {
            self.trouver(id).map(|o| o.url.clone()).unwrap_or_default()
        } else {
            origine.to_string()
        };
        let applicable = [adresse.clone(), retranscrire_interne(&adresse)]
            .iter()
            .any(|a| extensions::applicables(&self.extensions, a).iter().any(|e| e.id == ext));
        if !applicable {
            return Value::Null;
        }
        let site = extensions::site_de(&adresse);
        let (reponse, change) = extensions::appel_stockage(&mut self.ext_storage, ext, &site, op, payload);
        if change {
            self.profil.sauver_ext_storage(&self.ext_storage);
        }
        reponse
    }
}
