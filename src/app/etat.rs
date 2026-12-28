//! État poussé vers l'interface (rail, barre, pages internes).
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- etat vers l'interface

    pub(super) fn instantane(&self) -> Value {
        let now = maintenant_ms();
        let onglets: Vec<Value> = self
            .session
            .onglets
            .iter()
            .map(|o| {
                json!({
                    "id": o.id,
                    "url": o.url,
                    "urlCourte": urls::affichage_court(&o.url),
                    "titre": o.libelle(),
                    "fil": o.fil,
                    "domaine": o.domaine(),
                    "vitalite": (o.vitalite * 1000.0).round() / 1000.0,
                    "palier": vitality::palier(o.vitalite),
                    "eveille": o.eveille,
                    "ancre": o.ancre,
                    "epingle": o.epingle,
                    "alire": o.a_lire,
                    "chargement": o.chargement,
                    "actif": Some(o.id) == self.actif,
                    "favicon": o.favicon,
                    "interne": o.interne(),
                    "age": now.saturating_sub(o.cree_le) / 1000,
                    // Secondes depuis le dernier affichage de cet onglet. Sert au pli automatique
                    // des fils froids (ui/chrome.js) : la vitalite d'une session restauree est
                    // basse pour TOUS les onglets, donc elle seule replierait tout au demarrage.
                    "derniereVisite": now.saturating_sub(o.dernier_focus) / 1000,
                    "parent": o.parent,
                    "declencheur": o.declencheur.libelle(),
                    "rdv": o.rendez_vous,
                    "fermeture": o.fermeture,
                    "revenu": o.revenu,
                    // Haut-parleur du rail : l'onglet joue du son, et/ou son son est coupe.
                    "son": self.sonores.contains(&o.id),
                    "muet": self.muets.contains(&o.id),
                })
            })
            .collect();

        let fils: Vec<Value> = self
            .session
            .fils
            .iter()
            .map(|f| {
                let membres: Vec<TabId> = self
                    .session
                    .onglets
                    .iter()
                    .filter(|o| o.fil == f.id)
                    .map(|o| o.id)
                    .collect();
                json!({
                    "id": f.id,
                    "nom": f.nom,
                    "replie": f.replie,
                    "auto": f.auto_nom,
                    "domaine": weave::domaine_du_fil(f.id, &self.session.onglets),
                    "onglets": membres,
                    "cloison": f.cloison.as_ref().map(|c| json!({ "extensions": c.extensions })),
                    // La navigation privee se voit dans le rail : sans marque, un fil qui ne
                    // survivra pas au redemarrage ressemblerait aux autres.
                    "prive": f.prive,
                })
            })
            .collect();

        let suggestion = weave::suggestion_fusion(&self.session.fils, &self.session.onglets)
            .map(|(a, b, score)| {
                let nom = |id: ThreadId| {
                    self.session
                        .fils
                        .iter()
                        .find(|f| f.id == id)
                        .map(|f| f.nom.clone())
                        .unwrap_or_default()
                };
                json!({"a": a, "b": b, "nomA": nom(a), "nomB": nom(b), "score": (score * 100.0).round() / 100.0})
            });

        let actif = self.actif.and_then(|id| self.trouver(id));

        let extensions: Vec<Value> = self
            .extensions
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "nom": e.manifeste.name,
                    "version": e.manifeste.version,
                    "description": e.manifeste.description,
                    "active": e.active,
                    "accent": e.manifeste.accent,
                    "motifs": e.manifeste.matches,
                    "dossier": e.dossier.display().to_string(),
                })
            })
            .collect();

        let capsules: Vec<Value> = self
            .profil
            .lister_capsules()
            .into_iter()
            .map(|(chemin, nom)| json!({"nom": nom, "chemin": chemin.to_string_lossy()}))
            .collect();

        let budget = self.budget_json();
        // Cout reel des extensions : une seule extension Chrome active dans le profil principal
        // et un seul processus d'extension -> le chiffre est direct ; sinon, la mesure faite par
        // difference a son allumage.
        let actives_principal: Vec<String> = self
            .liste_extensions_chrome()
            .iter()
            .filter(|e| e["actif"].as_bool().unwrap_or(false))
            .filter_map(|e| e["id"].as_str().map(|s| s.to_string()))
            .collect();
        let direct = (actives_principal.len() == 1 && self.derniere_mesure.extensions_processus == 1)
            .then(|| (actives_principal[0].clone(), self.derniere_mesure.extensions_mo));
        // L'etat du moteur, quand il a repondu : « chargee » = elle tourne maintenant.
        let extensions_chrome_etat: Vec<Value> = self
            .liste_extensions_chrome()
            .into_iter()
            .map(|mut e| {
                let id = e["id"].as_str().unwrap_or("").to_string();
                e["chargee"] = match &self.moteur_extensions {
                    Some(m) => json!(m.get(&id).copied().unwrap_or(false)),
                    None => Value::Null,
                };
                match &direct {
                    Some((d, mo)) if *d == id => {
                        e["coutMo"] = json!((mo * 10.0).round() / 10.0);
                        e["coutDirect"] = json!(true);
                    }
                    _ => {
                        if let Some(c) = self.reglages.extensions_cout.get(&id) {
                            e["coutMo"] = json!(c.mo);
                            e["coutDirect"] = json!(false);
                        }
                    }
                }
                e
            })
            .collect();

        json!({
            "onglets": onglets,
            "fils": fils,
            "actif": self.actif,
            "filActif": actif.map(|o| o.fil),
            "url": actif.map(|o| urls::affichage_court(&o.url)).unwrap_or_default(),
            "urlBrute": actif.map(|o| o.url.clone()).unwrap_or_default(),
            "titre": actif.map(|o| o.libelle()).unwrap_or_default(),
            "chargement": actif.map(|o| o.chargement).unwrap_or(false),
            "interne": actif.map(|o| o.interne()).unwrap_or(true),
            "railReplie": self.rail_replie,
            // Hauteur utile de la fenetre (px logiques) : le menu ⋯ s'y borne. Sans elle, il
            // supposait toujours 720 px et sortait coupe d'une fenetre plus basse — le menu
            // « ne marchait pas » sur le portable du fils de Clement (2026-11-24).
            "hauteurFenetre": (self.window.inner_size().height as f64 / self.window.scale_factor()).round(),
            "largeurFenetre": (self.window.inner_size().width as f64 / self.window.scale_factor()).round(),
            "panneau": self.panneau_ouvert,
            "panneauNumero": self.panneau_numero,
            "version": crate::maj::ACTUELLE,
            "theme": self.reglages.theme,
            "railStyle": { "acces": self.reglages.rail_acces(), "onglets": self.reglages.rail_onglets() },
            // La teinte du site n'est poussee qu'en mode dynamique : ailleurs elle ne sert a rien.
            "teinteSite": if self.reglages.theme == "dynamique" { self.teinte_site() } else { None },
            "maj": self.maj.as_ref().map(|m| json!({ "version": m.version, "url": m.url })),
            "moteur": {
                "id": urls::moteur(&self.reglages.moteur).id,
                "nom": urls::moteur(&self.reglages.moteur).nom,
            },
            "moteurs": urls::MOTEURS
                .iter()
                .map(|m| json!({"id": m.id, "nom": m.nom, "langue": m.langue}))
                .collect::<Vec<_>>(),
            "barreExtensions": self.reglages.barre_extensions,
            "retourPossible": actif.and_then(|o| self.webviews.get(&o.id)).and_then(|w| w.can_go_back().ok()).unwrap_or(false),
            "avantPossible": actif.and_then(|o| self.webviews.get(&o.id)).and_then(|w| w.can_go_forward().ok()).unwrap_or(false),
            "vue": if self.vue_trame { "trame" } else { "page" },
            "extensions": extensions,
            "capsules": capsules,
            "suggestion": suggestion,
            "voletFavoris": self.zap_ouvert && self.volet_favoris,
            // « Ranger par site » : les fils d'un même site, que le rail propose de rassembler.
            "rangementSite": weave::regroupements_par_site(&self.session.fils, &self.session.onglets)
                .into_iter()
                .map(|(site, ids)| {
                    let n = self.session.onglets.iter().filter(|o| ids.contains(&o.fil)).count();
                    json!({ "site": if site == weave::SITE_TRAME { "Pages de Trame".to_string() } else { site }, "fils": ids, "onglets": n })
                })
                .collect::<Vec<_>>(),
            "budget": budget,
            "reglages": {
                "veilleAuto": self.reglages.veille_auto,
                "memoireBasse": self.reglages.memoire_basse,
                "budgetAuto": self.reglages.budget_auto,
                "nettoyerAdresses": self.reglages.nettoyer_adresses,
                "garderAffiliation": self.reglages.garder_affiliation,
                "antiPistage": self.reglages.anti_pistage.clone(),
                "pauseOnglets": self.reglages.pause_onglets,
                "memoireLecture": self.reglages.memoire_lecture,
                "astuces": self.reglages.astuces,
                "sansEchec": self.etat_sans_echec(),
                "reparation": self.compte_rendu_reparation.clone(),
                // Caches du moteur au démarrage (Dépannage) : taille et ce qui a été libéré, en Mo.
                "cacheMoteurMo": (self.bilan_nettoyage.avant - self.bilan_nettoyage.libere) / 1_048_576,
                "cacheLibereMo": self.bilan_nettoyage.libere / 1_048_576,
                "accelerationMaterielle": self.reglages.acceleration_materielle,
                "accelerationEnCours": self.acceleration_moteur.unwrap_or(self.reglages.acceleration_materielle),
                "rangement": self.etat_rangement(),
                "lectureExclus": self.reglages.lecture_exclus.clone(),
                "fenetresAutorisees": self.reglages.fenetres_autorisees.clone(),
                "parDefaut": self.par_defaut,
                "adressesNettoyees": self.adresses_nettoyees,
                "adressesBloquees": self.adresses_bloquees,
                "budget": self.reglages.budget_borne(),
                "barreExtensions": self.reglages.barre_extensions,
                "pleinEcran": self.reglages.plein_ecran.clone(),
                "barreFenetre": self.reglages.barre_fenetre(),
                "moteur": self.reglages.moteur.clone(),
                // Portier « tunnel obligatoire » : le reglage, et le tunnel reellement monte.
                "tunnelOblige": self.reglages.tunnel_oblige,
                "tunnel": self.tunnel.clone(),
                // Serveur MCP : le reglage, la porte reellement ouverte, et le port tenu.
                // Le JETON n'est pas ici : il ne defile pas dans l'interface (voir `mcpJeton`).
                "mcpActif": self.reglages.mcp_actif,
                "mcpCloisons": self.reglages.mcp_cloisons,
                "mcpActions": self.reglages.mcp_actions,
                "mcpOuvert": self.mcp_ouvert(),
                "mcpPort": self.mcp_port,
                // Le tunnel INTEGRE (VPN de Trame) : ce qui est importe, et son resume lisible.
                // Deux genres cohabitent : WireGuard (le `.conf`) et OpenVPN (le `.ovpn`).
                "tunnelImporte": self.tunnel_actif.as_ref().map(|c| match c {
                    crate::tunnel::Configuration::WireGuard(config) => json!({
                        "genre": "wireguard",
                        "nom": config.nom,
                        "resume": config.resume(),
                        "endpoint": config.endpoint,
                        "adresses": config.adresses,
                        "dns": config.dns,
                        "clePaire": config.cle_paire,
                        "allowedIps": config.allowed_ips,
                        "keepalive": config.keepalive,
                    }),
                    crate::tunnel::Configuration::OpenVpn { nom, identifiants, .. } => json!({
                        "genre": "openvpn",
                        "nom": nom,
                        "resume": format!("profil OpenVPN — identifiants {}", if identifiants.is_some() { "gardés" } else { "non requis" }),
                    }),
                }),
                // Pourquoi le tunnel integre n'a pas monte, quand c'est le cas : l'interface
                // l'affiche tel quel, sinon la panne reste dans le journal.
                "tunnelErreur": self.tunnel_erreur.clone(),
                // Instant du dernier import réussi : l'interface s'en sert pour proposer le
                // redémarrage même quand on réimporte le même profil (identité inchangée).
                "tunnelImporteLe": self.tunnel_importe_le,
                // Toutes les configurations rangees (plusieurs pays) et celle qui est active.
                "tunnels": Self::etat_tunnels(self.profil.racine()),
            },
            "profil": self.profil.racine().display().to_string(),
            "dossierExtensions": self.profil.dossier_extensions().display().to_string(),
            "dossierExtensionsChrome": self.extensions_chrome.display().to_string(),
            "extensionsChrome": extensions_chrome_etat,
            "installations": self.installations.clone(),
            "extensionsEpinglees": self.reglages.extensions_epinglees.clone(),
            "panneauExtension": self.panneau_extension.clone(),
            "chromeDisponibles": self.chrome_disponibles,
            "version": env!("CARGO_PKG_VERSION"),
            "fenetre": { "style": self.reglages.barre_fenetre(), "agrandie": self.window.is_maximized() },
            "carnet": self.carnet_json(),
            "sauvegarde": {
                // Le catalogue des contenus vient d'ici, pas du HTML : deux listes ecrites a
                // deux endroits finissent toujours par diverger, et l'interface proposerait
                // alors une case qui ne sauvegarde rien.
                "contenus": crate::sauvegarde::CONTENUS
                    .iter()
                    .map(|c| json!({
                        "cle": c.cle,
                        "libelle": c.libelle,
                        "detail": c.detail,
                        "defaut": c.defaut,
                    }))
                    .collect::<Vec<_>>(),
                "restauration": self.restauration.as_ref().map(|(chemin, resume, contenus)| json!({
                    "fichier": chemin.display().to_string(),
                    "resume": resume,
                    "contenus": contenus,
                    "choix": self.restauration_choix,
                })),
                "motDePasseMin": crate::coffre::LONGUEUR_MIN,
            },
            "historique": self.historique.len(),
            "telechargements": self.telechargements_json(),
            // Ce que la page des reglages montre de la sauvegarde automatique : l'etat vient
            // d'ici, elle ne le devine pas.
            "sauvegardeAuto": {
                "actif": self.reglages.sauvegarde_auto,
                "dossier": self.reglages.dossier_sauvegardes,
                "heures": self.reglages.sauvegarde_heures_bornees(),
                "garder": self.reglages.sauvegarde_garder_bornees(),
                "heuresPossibles": crate::model::SAUVEGARDE_HEURES,
                "garderPossibles": crate::model::SAUVEGARDE_GARDER,
                "enCours": self.auto_en_cours.is_some(),
                "derniere": self.auto_etat.derniere_ms,
                "fichier": self.auto_etat.fichier,
                "erreur": self.auto_etat.erreur,
                "effaces": self.auto_etat.effaces,
                // Un interrupteur allume sans dossier ne sauvegarde rien : l'interface doit
                // pouvoir le dire plutot que de laisser croire que c'est en place.
                "pret": self.reglages.sauvegarde_auto_prete(),
            },
            "zap": {
                "ouvert": self.zap_ouvert,
                "domaine": self.domaine_actif(),
                // La page ouverte (chemin, sans `?…`) : « seulement sur cette page » dans la fiche.
                "chemin": self.actif
                    .and_then(|id| self.trouver(id))
                    .and_then(|o| url::Url::parse(&o.url).ok())
                    .map(|u| u.path().to_string())
                    .unwrap_or_default(),
                "regles": self.zap_regles.iter().enumerate().map(|(index, r)| json!({
                    "index": index,
                    "domaine": r.domaine,
                    "selecteur": r.selecteur,
                    "libelle": r.libelle,
                    "actif": r.actif,
                    "texte": r.texte,
                    "action": r.action,
                    "nomAction": r.nom_action(),
                    "valeur": r.valeur,
                    "paquet": r.paquet,
                    "titre": r.titre,
                    "chemin": r.chemin,
                    "genre": crate::model::genre_selecteur(&r.selecteur),
                    "fragile": r.fragile(),
                    // Servie par le protocole (`/zap-apercu/<fichier>`), jamais en `data:` dans
                    // l'etat : il part plusieurs fois par seconde vers chaque surface.
                    "apercu": if r.apercu.is_empty() { String::new() } else { format!("/zap-apercu/{}", r.apercu) },
                    "vuLe": r.vu_le,
                    // Nombre d'elements attrapes dans l'onglet affiche (absent : pas mesure).
                    "n": self.actif
                        .and_then(|a| self.zap_comptes.get(&a))
                        .and_then(|c| c.iter().find(|(i, _)| *i == index).map(|(_, n)| *n)),
                })).collect::<Vec<_>>(),
                "paquets": crate::model::paquets_zap().iter().map(|p| json!({
                    "id": p.id,
                    "titre": p.titre,
                    "avertissement": p.avertissement,
                })).collect::<Vec<_>>(),
                "maintenant": maintenant_ms(),
            },
        })
    }

    /// Demande l'envoi de l'etat aux surfaces. L'envoi lui-meme est regroupe : au plus un par
    /// image (16 ms), toujours le plus recent, fait par `vider_etat` en fin de tour de boucle.
    ///
    /// Mesure du 2026-11-23 (vrai binaire, seance de 17 s) : 118 etats de 13 Ko pousses, dont
    /// 40 % moins de 16 ms apres le precedent — chacun reconstruit en Rust et redessine par le
    /// rail, la barre et les pages internes, alors qu'un ecran n'en montre qu'un par image.
    pub(super) fn pousser_etat(&mut self) {
        self.etat_a_envoyer = true;
    }

    /// Fin de tour de la boucle : envoie l'etat en attente si la derniere image est passee ;
    /// sinon rend l'instant ou revenir (la boucle s'y reveille d'elle-meme).
    pub fn vider_etat(&mut self) -> Option<std::time::Instant> {
        if !self.etat_a_envoyer {
            return None;
        }
        let image = std::time::Duration::from_millis(16);
        let echeance = self.dernier_envoi_etat + image;
        if std::time::Instant::now() < echeance {
            return Some(echeance);
        }
        self.envoyer_etat();
        None
    }

    /// Envoi immediat, pour ce qui ne peut pas attendre la fin du tour (un reveil d'onglet qui
    /// va bloquer la boucle 100 ms : le rail montre d'abord l'onglet choisi).
    pub(super) fn envoyer_etat(&mut self) {
        self.etat_a_envoyer = false;
        self.dernier_envoi_etat = std::time::Instant::now();        let etat = self.instantane();
        let js = format!("window.trame && window.trame.etat({etat})");
        if let Some(w) = &self.rail {
            let _ = w.evaluate_script(&js);
        }
        if let Some(w) = &self.barre {
            let _ = w.evaluate_script(&js);
        }
        if let Some(w) = &self.vue {
            let _ = w.evaluate_script(&js);
        }
        self.dire_au_panneau(&js);
        // La page d'accueil interne a besoin du meme etat : c'est elle qui montre les fils.
        let internes: Vec<TabId> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.interne() && self.webviews.contains_key(&o.id))
            .map(|o| o.id)
            .collect();
        for id in internes {
            if let Some(w) = self.webviews.get(&id) {
                let _ = w.evaluate_script(&js);
            }
        }
        if let Some(o) = self.actif.and_then(|id| self.trouver(id)) {
            let titre = o.libelle();
            self.window.set_title(&format!("{titre} — Trame"));
        }
    }

    /// Le budget tel que l'interface l'affiche : memoire reelle, onglets, plafond effectif, et
    /// ce que coutent les extensions (total exact des processus `--extension-process`).
    pub(super) fn budget_json(&self) -> Value {
        let m = &self.derniere_mesure;
        let arrondi = |v: f64| (v * 10.0).round() / 10.0;
        json!({
            "reveilles": self.webviews.len(),
            "endormis": self.session.onglets.iter().filter(|o| !o.eveille).count(),
            "mo": arrondi(self.memoire_mo),
            "processus": self.memoire_processus,
            "plafond": self.budget_courant(),
            "plafondChoisi": self.reglages.budget_borne(),
            "auto": self.reglages.budget_auto,
            "dispoMo": arrondi(m.dispo_mo),
            "extensionsMo": arrondi(m.extensions_mo),
            "extensionsProcessus": m.extensions_processus,
        })
    }

    pub(super) fn pousser_budget(&mut self) {
        let budget = self.budget_json();
        let js = format!("window.trame && window.trame.budget({budget})");
        for w in [
            self.rail.as_ref(),
            self.barre.as_ref(),
            self.vue.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = w.evaluate_script(&js);
        }
        self.dire_au_panneau(&js);
    }

    /// Script pour le panneau de droite, seulement s'il montre une page de Trame : une extension
    /// y recevait tout l'etat, onglets prives et historique compris (mesure du 2026-12-23). Le
    /// script reverifie sa page : le panneau peut en changer entre l'envoi et l'execution.
    pub(super) fn dire_au_panneau(&self, js: &str) {
        let Some(w) = &self.zap else { return };
        if !w.url().is_ok_and(|url| page_de_trame(&url)) {
            return;
        }
        if let Err(e) = w.evaluate_script(&format!("if (location.hostname === \"trame.localhost\") {{ {js}\n}}")) {
            alerte!("panneau de droite : evaluate_script a echoue : {e}");
        }
    }

    pub(super) fn signaler(&mut self, message: &str) {
        info!("toast : {message}");
        let js = format!(
            "window.trame && window.trame.toast({})",
            serde_json::to_string(message).unwrap_or_else(|_| "\"\"".to_string())
        );
        // Un seul endroit : la barre, toujours visible. Envoye a toutes les surfaces, le meme
        // message s'affichait deux fois — dont une, tassee sur trois lignes, par-dessus les
        // boutons du pied du rail (constate le 2026-11-21).
        if let Some(w) = self.barre.as_ref().or(self.rail.as_ref()) {
            let _ = w.evaluate_script(&js);
        }
    }

    /// Toast de la barre avec un bouton : un clic renvoie `{ m: message }` à l'hôte.
    pub(super) fn signaler_avec_action(&mut self, texte: &str, libelle: &str, message: &str) {
        info!("toast : {texte} [{libelle}]");
        let js = format!(
            "window.trame && window.trame.toast({}, {})",
            serde_json::to_string(texte).unwrap_or_else(|_| "\"\"".to_string()),
            serde_json::json!({ "libelle": libelle, "m": message })
        );
        if let Some(w) = self.barre.as_ref().or(self.rail.as_ref()) {
            let _ = w.evaluate_script(&js);
        }
    }

    /// Toast de la barre avec DEUX boutons (2026-12-13) : chacun renvoie `{ m: ... }` à l'hôte.
    /// Sert à la fenêtre bloquée : « Ouvrir à côté » ou « Toujours autoriser ce site ».
    pub(super) fn signaler_avec_deux_actions(
        &mut self,
        texte: &str,
        premier: (&str, &str),
        second: (&str, &str),
    ) {
        info!("toast : {texte} [{} | {}]", premier.0, second.0);
        let js = format!(
            "window.trame && window.trame.toast({}, {})",
            serde_json::to_string(texte).unwrap_or_else(|_| "\"\"".to_string()),
            serde_json::json!({ "actions": [
                { "libelle": premier.0, "m": premier.1 },
                { "libelle": second.0, "m": second.1 },
            ] })
        );
        if let Some(w) = self.barre.as_ref().or(self.rail.as_ref()) {
            let _ = w.evaluate_script(&js);
        }
    }

    pub(super) fn eval_sur(&self, source: Source, js: &str) {
        let cible = match source {
            Source::Rail => self.rail.as_ref(),
            Source::Barre => self.barre.as_ref(),
            Source::Vue => self.vue.as_ref(),
            Source::Zap => return self.dire_au_panneau(js),
            Source::Apercu => self.apercu.as_ref(),
            Source::Onglet(id) => self.webviews.get(&id),
        };
        if let Some(w) = cible {
            if let Err(e) = w.evaluate_script(js) {
                alerte!("evaluate_script a echoue : {e}");
            }
        }
    }
}
