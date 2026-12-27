//! Démarrage : création des surfaces, du moteur, restauration de la session.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- demarrage

    pub(super) fn charger_donnees(&mut self) {
        self.session = self.profil.charger_session();        self.historique = self.profil.charger_historique();
        // Une restauration a-t-elle eu lieu au demarrage ? (elle s'applique avant la lecture,
        // cf. `sauvegarde::appliquer_restauration_en_attente`) Le compte rendu s'annonce au
        // premier battement, quand la barre existe.
        self.message_restauration = crate::sauvegarde::message_de_restauration(self.profil.racine());
        // Format 2 : cloisonne par site (`extensions::migrer_stockage`, revue du 2026-12-06).
        let lu = self.profil.charger_ext_storage();
        let ancien = lu.get("__format").and_then(Value::as_u64) != Some(extensions::FORMAT_STOCKAGE);
        self.ext_storage = extensions::migrer_stockage(lu);
        if ancien {
            info!("stockage des extensions : passe au format cloisonne par site");
            self.profil.sauver_ext_storage(&self.ext_storage);
        }
        self.reglages = self.profil.charger_reglages();
        // Avant la 0.4.125, le sélecteur de dossier pouvait enregistrer un message d'erreur de
        // PowerShell à la place du dossier (« + FullyQualifiedErrorId : … ») : on l'oublie, pour
        // que les Réglages redemandent un dossier au lieu d'afficher ce texte.
        if self.reglages.oublier_dossiers_invalides() {
            self.profil.sauver_reglages(&self.reglages);
            self.message_demarrage = Some("Le dossier choisi pour les sauvegardes ou les téléchargements était illisible : choisis-le à nouveau (Réglages).".into());
        }
        if crate::moteur_perdu::relance().is_some() {
            self.ajouter_message_demarrage(
                "Le moteur d'affichage s'est arrêté : Trame a redémarré et rouvert tes onglets.",
            );
        }
        self.appliquer_nettoyage();
        // Telechargements : la liste, et ceux qu'une fermeture a coupes en route.
        *self.dossier_dl.borrow_mut() = self.dossier_telechargements();
        crate::telechargements::regler_rangement(&self.reglages.rangement);
        self.telechargements = self.profil.charger_telechargements();
        let mut repris = 0;
        let mut coupes = 0;
        for t in self.telechargements.iter_mut().filter(|t| t.actif()) {
            // Fichier complet sur le disque : le moteur a omis de le dire (WebView2 #5638), et
            // la liste n'a jamais recu son evenement de fin. Ce n'est pas une coupure, et il
            // serait faux de proposer de le retelecharger : on le reconnait termine.
            if crate::telechargements::fichier_complet(&t.chemin, t.total) {
                t.etat = "termine".into();
                t.fin = if t.fin > 0 { t.fin } else { t.debut };
                if let Some(total) = t.total {
                    t.recu = t.recu.max(total);
                }
                repris += 1;
            } else {
                t.etat = "interrompu".into();
                t.raison = crate::telechargements::raison_lisible(41);
                coupes += 1;
            }
        }
        if repris > 0 {
            info!("telechargements : {repris} termine(s) reconnu(s) a la relecture (le moteur ne l'avait pas dit)");
        }
        if repris + coupes > 0 {
            self.profil.sauver_telechargements(&self.telechargements);
        }
        // Mise a jour : la fiche produit est lue en fil annexe, pour ne pas retarder l'affichage.
        // Un profil jetable (`TRAME_PROFIL`, celui des bancs d'essai) ne va pas chercher de mise
        // a jour : un essai ne doit ni ouvrir d'onglet ni telecharger quoi que ce soit.
        // Les notes des versions (page « Nouveautes », resume de la proposition) sont lues AVANT la
        // fiche, dans le meme fil : la proposition qui suit peut ainsi dire ce que la version apporte.
        // Un banc d'essai ne les lit que s'il donne sa propre source (`TRAME_NOUVEAUTES_SOURCE`) ;
        // `TRAME_SONDE_MAJ=X.Y.Z` y simule une mise a jour proposee (le popup, sans rien telecharger).
        self.nouveautes = crate::nouveautes::charger(&self.profil.racine().join("nouveautes.json"));
        let banc = std::env::var_os("TRAME_PROFIL").is_some();
        let lire_notes = !banc || std::env::var_os("TRAME_NOUVEAUTES_SOURCE").is_some();
        let sonde_maj = std::env::var("TRAME_SONDE_MAJ").ok().filter(|_| banc);
        if lire_notes || !banc || sonde_maj.is_some() {
            self.nouveautes_en_cours = lire_notes;
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                if lire_notes {
                    let _ = proxy.send_event(UserEvent::Nouveautes(crate::nouveautes::telecharger()));
                }
                if let Some(version) = sonde_maj {
                    std::thread::sleep(std::time::Duration::from_secs(6));
                    let url = "http://127.0.0.1:9/sonde-maj.exe".to_string();
                    let _ = proxy.send_event(UserEvent::Maj(Some(crate::maj::Nouveaute { version, url })));
                } else if !banc {
                    let nouveaute = crate::maj::verifier(crate::maj::ACTUELLE);
                    let _ = proxy.send_event(UserEvent::Maj(nouveaute));
                }
            });
        }
        self.extensions_chrome = self.profil.racine().join("extensions-chrome");
        protocol::definir_extensions_chrome(self.extensions_chrome.clone());
        protocol::definir_apercus_zap(self.profil.racine().join("zap-apercus"));
        // Avant que le moteur ne lance les service workers : `chrome.windows.create` rendu
        // conforme (passkey de Bitwarden). N'ecrit que ce qui manque, ne reinstalle rien.
        extensions_chrome::adapter_toutes(&self.dossiers_extensions_chrome());
        self.zap_regles = self.profil.charger_zap();
        // Paquets de regles livres (« YouTube sans Shorts »…) : proposes une seule fois.
        let (ajoutees, traites) =
            crate::model::installer_paquets_zap(&mut self.zap_regles, &self.reglages.paquets_zap);
        if !traites.is_empty() {
            self.reglages.paquets_zap.extend(traites.iter().cloned());
            self.profil.sauver_reglages(&self.reglages);
            self.profil.sauver_zap(&self.zap_regles);
            info!("zappeur : paquet(s) {} installe(s), {ajoutees} regle(s) ajoutee(s)", traites.join(", "));
        }
        self.charger_carnet();
        info!("zappeur : {} regle(s) de masquage", self.zap_regles.len());
        if let Err(e) = std::fs::create_dir_all(&self.extensions_chrome) {
            alerte!("extensions Chrome : dossier impossible ({e})");
        }
        // On materialise les reglages au premier lancement : un fichier present vaut mieux
        // qu'un defaut invisible quand on veut verifier ce qui est reellement applique.
        if !self.profil.fichier_reglages().exists() {
            self.profil.sauver_reglages(&self.reglages);
        }
        info!(
            "moteur de recherche : {} (barre d'extensions : {})",
            urls::moteur(&self.reglages.moteur).nom,
            self.reglages.barre_extensions
        );
        self.profil.amorcer_extensions(&self.racine_extensions_livrees());
        self.verifier_apres_mise_a_jour();
        // 0.4.104 : « stricte » -> « equilibree », une seule fois (YouTube croyait a un bloqueur).
        if let Some(change) = self.reglages.migrer_pistage() {
            self.profil.sauver_reglages(&self.reglages);
            if change {
                info!("anti-pistage : stricte -> equilibree (passage unique de la 0.4.104)");
                self.ajouter_message_demarrage(
                    "Protection anti-pistage passée en « Équilibrée » : en « Stricte », YouTube \
                     croyait à un bloqueur de pub. Réglages → Confidentialité pour la changer.",
                );
            }
        }
        // 0.4.105 : plus rien ne bloque la pub sur YouTube (il bloquait la lecture), une fois.
        if let Some(saute_pub) = self.reglages.migrer_pub_youtube() {
            self.profil.sauver_reglages(&self.reglages);
            let regles = crate::model::couper_regles_pub(&mut self.zap_regles);
            if regles > 0 {
                self.profil.sauver_zap(&self.zap_regles);
            }
            if saute_pub || regles > 0 {
                info!("pub YouTube : saute-pub coupe (il etait {}), {regles} regle(s) de pub du zappeur coupee(s)", if saute_pub { "allume" } else { "deja coupe" });
                self.ajouter_message_demarrage(
                    "Saute-pub et règles de pub du zappeur coupés : YouTube bloquait la lecture \
                     (vidéo noire). On peut les rallumer, à ses risques.",
                );
            }
        }
        // 0.4.121 : les regles choisies par position portaient le texte du jour (« Skincare
        // Time… ») ; elles prennent un nom qui dit ce qu'elles visent, une fois.
        if !self.reglages.zap_noms_revus {
            self.reglages.zap_noms_revus = true;
            self.profil.sauver_reglages(&self.reglages);
            let n = crate::model::revoir_noms_zap(&mut self.zap_regles);
            if n > 0 {
                self.profil.sauver_zap(&self.zap_regles);
                info!("zappeur : {n} regle(s) reperee(s) par position renommee(s)");
                self.ajouter_message_demarrage(&format!(
                    "Masquer des éléments : {n} règle(s) visaient une position (« le 2e rayon ») sous le nom \
                     d'une vidéo. Elles sont renommées et marquées ⚠ : ouvrez leur fiche pour les rechoisir."
                ));
            }
        }
        self.extensions = extensions::charger(&self.profil.dossier_extensions());
        self.appliquer_etat_extensions();
        self.rail_replie = self.session.rail_replie;

        if self.session.onglets.is_empty() {
            let now = maintenant_ms();
            let fil = Fil::neuf(1, "Depart".to_string(), now);
            let mut o = Onglet::neuf(
                1,
                urls::NOUVEL_ONGLET.to_string(),
                1,
                Declencheur::NouvelOnglet,
                now,
            );
            o.titre = "Nouvel onglet".to_string();
            self.session.fils.push(fil);
            self.session.onglets.push(o);
            self.session.actif = Some(1);
            self.session.prochain_onglet = 2;
            self.session.prochain_fil = 2;
            self.modifie = true;
        } else {
            // Reprise : tous les onglets demarrent en veille, seul l'actif s'eveille.
            for o in self.session.onglets.iter_mut() {
                o.eveille = false;
            }
            self.session.prochain_onglet = self
                .session
                .onglets
                .iter()
                .map(|o| o.id)
                .max()
                .unwrap_or(0)
                .max(self.session.prochain_onglet)
                + 1;
            self.session.prochain_fil = self
                .session
                .fils
                .iter()
                .map(|f| f.id)
                .max()
                .unwrap_or(0)
                .max(self.session.prochain_fil)
                + 1;
        }
    }

    pub(super) fn creer_surfaces(&mut self) {
        // Le tunnel integre doit etre en place AVANT la premiere webview : son adresse devient le
        // proxy de tout l'environnement WebView2, et ca ne se change plus apres.
        self.demarrer_tunnel_integre();
        self.rail = self.creer_surface("rail", Source::Rail);
        // Filet : si le moteur refuse encore (ancienne instance pas tout a fait partie), on
        // reessaie plutot que de laisser une application muette.
        for essai in 1..=3 {
            if self.rail.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1_500));
            info!("surface rail : nouvel essai {essai}/3");
            self.rail = self.creer_surface("rail", Source::Rail);
        }
        self.barre = self.creer_surface("barre", Source::Barre);
        self.appliquer_anti_pistage(None);
        self.appliquer_geometrie();
        if self.rail.is_none() || self.barre.is_none() {
            alerte!("interface : une surface n'a pas pu etre creee, l'application sera muette");
        }
    }

    /// Démarre le tunnel intégré si le portier l'exige et qu'une configuration est importée.
    ///
    /// Échec (pas de réseau, clé refusée, pair muet) : on le dit, on ne démarre rien, et le
    /// portier fait son travail — aucune page ne s'ouvre plutôt qu'une page hors tunnel.
    pub(super) fn demarrer_tunnel_integre(&mut self) {
        if !self.reglages.tunnel_oblige {
            return;
        }
        // Le genre de la configuration active décide du moteur — c'est le seul endroit où Trame
        // sait qu'il y a deux moteurs. Le reste (piles, SOCKS5, portier) est commun.
        let Some(active) = self.tunnel_actif.clone() else { return };
        let nom = match &active {
            crate::tunnel::Configuration::WireGuard(config) => config.endpoint.clone(),
            crate::tunnel::Configuration::OpenVpn { nom, .. } => nom.clone(),
        };
        let demarrage = match active {
            crate::tunnel::Configuration::WireGuard(config) => {
                let prepare = config.clone();
                crate::mandataire::demarrer_tunnel(move || {
                    let session = crate::vpn::connecter(&prepare, std::time::Duration::from_secs(10))?;
                    let parametres = crate::moteur::Parametres::depuis_wireguard(&prepare);
                    Ok((Box::new(session) as Box<dyn crate::moteur::Tunnel>, parametres))
                })
            }
            crate::tunnel::Configuration::OpenVpn { profil, identifiants, .. } => {
                let prepare = (profil, identifiants);
                crate::mandataire::demarrer_tunnel(move || {
                    // Cloné à chaque montage : le fil du mandataire rappelle cette préparation
                    // pour remonter un tunnel tombé.
                    let (profil, identifiants) = prepare.clone();
                    let session = crate::ovpn::Session::connecter(
                        &profil,
                        identifiants,
                        crate::ovpn::DELAI_MONTAGE,
                    )?;
                    let parametres = session.parametres();
                    Ok((Box::new(session) as Box<dyn crate::moteur::Tunnel>, parametres))
                })
            }
        };
        match demarrage {
            Ok(mandataire) => {
                info!("tunnel intégré : mandataire sur {} ({nom})", mandataire.adresse());
                self.mandataire = Some(mandataire);
                self.tunnel_erreur = None;
                self.tunnel_verifie = 0;
                self.verifier_tunnel(true);
            }
            Err(e) => {
                alerte!("tunnel intégré : démarrage impossible ({e})");
                // La phrase reste affichée tant que ça ne monte pas : c'est elle qui dit quoi
                // regarder (clé non reconnue, port filtré, adresses essayées).
                self.tunnel_erreur = Some(e.clone());
                self.signaler(&format!("Tunnel : démarrage impossible ({e})"));
            }
        }
    }

    /// Active le moteur d'extensions de WebView2.
    ///
    /// Deux points appris dans la source de wry (0.57, `webview2/mod.rs`) :
    ///   - `with_extensions_path` installe **chaque sous-dossier** du chemin via
    ///     `ICoreWebView2Profile7::AddBrowserExtension` — c'est le vrai moteur de Chromium,
    ///     pas notre injecteur ;
    ///   - l'installation se fait **au niveau du profil**, donc on ne transmet le chemin
    ///     qu'a la premiere webview creee : le redonner a chaque onglet reinstallerait tout.
    ///
    /// Toutes les webviews doivent avoir le MEME reglage, sinon WebView2 refuse la connexion
    /// a un environnement deja lance (ERROR_INVALID_STATE). D'ou l'appel systematique ici.
    pub(super) fn habiller<'a>(&mut self, builder: WebViewBuilder<'a>) -> WebViewBuilder<'a> {
        use wry::WebViewBuilderExtWindows;
        // WebView2 consomme les raccourcis de navigateur (Ctrl+W, Ctrl+R, F5, Ctrl+F…) avant
        // que la page ne les voie : constate ici, Ctrl+W ne fermait aucun onglet. On les
        // desactive — les raccourcis de Trame sont geres par le script d'amorce de l'onglet.
        // `TRAME_SANS_EXTENSIONS_CHROME` (diagnostic) : demarrer sans le moteur d'extensions, pour
        // comparer — rien n'est desinstalle, les dossiers restent en place.
        // Le mode sans échec (`sans_echec.rs`) fait la même chose, pour toute la session.
        let sans_ext = std::env::var("TRAME_SANS_EXTENSIONS_CHROME").is_ok() || crate::sans_echec::actif().is_some();
        let builder = builder
            .with_browser_extensions_enabled(!sans_ext)
            .with_browser_accelerator_keys(false);
        // Les extensions ne sont PLUS reinstallees au demarrage (`with_extensions_path`).
        // WebView2 les garde d'une fois sur l'autre ; les reinstaller a chaque lancement les
        // rechargeait pendant que la premiere page chargeait, et coupait le flux du service
        // worker de YouTube (page bloquee en « loading », F5 la reparait) — mesure du
        // 2026-11-22 sur le profil reel, port de debogage a l'appui. Seules les extensions que
        // le moteur n'a pas encore sont ajoutees, une fois sa liste connue
        // (`aligner_extensions_au_demarrage`).
        let _ = sans_ext;
        self.extensions_chrome_amorcees = true;
        // Le tunnel intégré, quand il tourne : WebView2 traverse notre SOCKS5 local. Le réglage
        // vaut pour l'ENVIRONNEMENT, donc il doit être posé dès la première webview — d'où le
        // démarrage du mandataire dans `creer_surfaces`, avant le rail et la barre.
        let premiere = self.acceleration_moteur.is_none();
        let acceleration = *self.acceleration_moteur.get_or_insert(self.reglages.acceleration_materielle);
        if premiere && !acceleration {
            info!("moteur : accélération matérielle coupée (réglage)");
        }
        let arguments = match &self.mandataire {
            Some(mandataire) => {
                info!("tunnel : proxy {} posé sur la webview", mandataire.adresse());
                arguments_navigateur_tunnel(mandataire.port())
            }
            // Tunnel exigé mais aucune configuration lisible : le moteur est branché sur un port
            // fermé, pour que rien ne sorte — ni les pages, ni les extensions (Bitwarden), ni le
            // moteur lui-même (avant la 0.4.96, ils sortaient en direct).
            None if self.reglages.tunnel_oblige => {
                let port = crate::mandataire::port_ferme();
                info!("tunnel : exigé mais absent, le moteur est coupé d'Internet (port fermé {port})");
                arguments_navigateur_tunnel(port)
            }
            None => ARGUMENTS_NAVIGATEUR.to_string(),
        };
        builder.with_additional_browser_args(avec_acceleration(arguments, acceleration))
    }

    /// Au demarrage, une fois la liste du moteur connue : ajoute les extensions du dossier que
    /// le moteur n'a pas (premiere installation, dossier depose a la main). En silence : ni
    /// message, ni rechargement de page.
    pub(super) fn aligner_extensions_au_demarrage(&mut self, chargees: &[crate::moteur_ext::Chargee]) {
        let Some(barre) = self.barre.as_ref() else { return };
        let manquantes: Vec<(String, String)> = self
            .liste_extensions_chrome()
            .iter()
            .filter(|e| e["actif"].as_bool().unwrap_or(false) && e["valide"].as_bool().unwrap_or(false))
            .filter_map(|e| Some((e["id"].as_str()?.to_string(), e["nom"].as_str().unwrap_or("").to_string())))
            .filter(|(id, nom)| !chargees.iter().any(|c| &c.id == id || (!nom.is_empty() && &c.nom == nom)))
            .collect();
        for (id, nom) in manquantes {
            info!("extensions Chrome : {id} absente du moteur, ajoutee");
            // Le moteur repond avec SON identifiant (l'empreinte du chemin pour une extension
            // sans cle) : on reconnait la reponse par l'identifiant du dossier ou par le nom.
            self.ajouts_silencieux.insert(id.clone());
            if !nom.is_empty() {
                self.ajouts_silencieux.insert(nom);
            }
            crate::moteur_ext::ajouter(barre, self.proxy.clone(), &self.extensions_chrome.join(&id), &id);
        }
        // Extensions deja chargees dont le service worker vient de recevoir l'adaptateur WebView2 :
        // Chromium garde l'ancien en cache, on les recharge une seule fois (meme dossier, donnees
        // gardees), en silence. Le temoin empeche de recommencer aux demarrages suivants.
        let dossiers = self.dossiers_extensions_chrome();
        for c in chargees {
            if !extensions_chrome::a_recharger(&dossiers, &c.id) {
                continue;
            }
            info!("extensions Chrome : {} rechargee une fois pour l'adaptateur WebView2", c.id);
            self.ajouts_silencieux.insert(c.id.clone());
            if !c.nom.is_empty() {
                self.ajouts_silencieux.insert(c.nom.clone());
            }
            crate::moteur_ext::ajouter(barre, self.proxy.clone(), &self.extensions_chrome.join(&c.id), &c.id);
            extensions_chrome::noter_rechargee(&dossiers, &c.id);
        }
        self.reinstaller_apres_restauration();
    }

    /// Après une restauration : les extensions de la sauvegarde qui manquaient sont reprises au
    /// Chrome Web Store, une par une (leurs réglages, eux, sont déjà en place).
    pub(super) fn reinstaller_apres_restauration(&mut self) {
        if crate::sans_echec::actif().is_some() {
            return;
        }
        let liste = crate::sauvegarde_ext::prendre_a_reinstaller(self.profil.racine());
        if liste.is_empty() {
            return;
        }
        let noms: Vec<String> = liste.iter().filter_map(|e| e["nom"].as_str().map(str::to_string)).collect();
        info!("restauration : reinstallation de {} extension(s) depuis le magasin", liste.len());
        for e in &liste {
            if let Some(id) = e["id"].as_str() {
                self.lancer_installation(installation::Demande::Magasin { id: id.to_string(), source: "magasin".into() });
            }
        }
        self.signaler(&format!("Restauration : réinstallation depuis le magasin de {}.", noms.join(", ")));
    }

    /// Garde-fou de navigation : refuse les adresses internes de Chromium.
    ///
    /// `chrome-search://local-ntp/local-ntp.html` est la page d'accueil interne du moteur.
    /// Un code de page qui y navigue (`location`, ou un repli de popup d'extension) laissait la
    /// webview sur « ERR_INVALID_URL », sans retour possible — constate le 2026-11-21 sur la
    /// popup Bitwarden ouverte dans le panneau de droite. Refuser la navigation garde la page
    /// en place et rend le refus visible.
    pub(super) fn garde_navigation(&self, origine: Option<TabId>) -> impl Fn(String) -> bool + 'static {
        let proxy = self.proxy.clone();
        let tunnel = self.tunnel_bloque.clone();
        let sites_epingles = self.sites_epingles.clone();
        let navigations_voulues = self.navigations_voulues.clone();
        move |url: String| {
            if urls::interne_chromium(&url) {
                let _ = proxy.send_event(UserEvent::NavigationRefusee(url));
                return false;
            }
            // Onglet EPINGLE : il garde son site (choix de Clement, 2026-12-13). Un lien suivi
            // dedans qui mene ailleurs est refuse ici — la tuile ne se fait plus remplacer en
            // douce — et l'adresse part dans un onglet normal. Sauf si la navigation a ete
            // DEMANDEE pour cet onglet (barre d'adresse, Couture) : la, on l'a voulue ici.
            if let Some(id) = origine {
                let demandee = navigations_voulues
                    .lock()
                    .map(|mut v| v.remove(&id))
                    .unwrap_or(false);
                let attendu = sites_epingles.lock().ok().and_then(|c| c.get(&id).cloned());
                if !demandee {
                    if let Some(site_epingle) = attendu {
                        let vise = urls::domaine_enregistrable(&url);
                        let dedans = vise.is_empty()
                            || vise == site_epingle
                            || url.starts_with("chrome-extension://")
                            || urls::interne_ou_locale(&url);
                        if !dedans {
                            info!(
                                "onglet {id} : epingle ({site_epingle}) -> hors de son site, nouvel onglet : {}",
                                urls::affichage_court(&url)
                            );
                            let _ = proxy.send_event(UserEvent::EpingleHorsSite { onglet: id, url });
                            return false;
                        }
                    }
                }
            }
            // Portier « tunnel obligatoire » : aucun site ne s'ouvre tant qu'aucun tunnel n'est
            // monte. Les pages internes (reglages, tunnel, nouvel onglet) restent joignables,
            // sinon on ne pourrait meme pas eteindre le reglage — et une adresse locale ne sort
            // pas de la machine, donc elle ne fuit rien.
            if tunnel.load(std::sync::atomic::Ordering::Relaxed) && !urls::interne_ou_locale(&url) {
                let _ = proxy.send_event(UserEvent::TunnelBloque {
                    onglet: origine,
                    url,
                });
                return false;
            }
            true
        }
    }

    /// Protection anti-pistage du profil de `webview` (la barre, donc le profil principal, si
    /// `None`). Chaque profil de cloison la recoit a la creation de sa premiere webview.
    pub(super) fn appliquer_anti_pistage(&self, webview: Option<&WebView>) {
        // `TRAME_SANS_ANTI_PISTAGE` (diagnostic) : ne pas toucher au reglage du profil.
        if std::env::var("TRAME_SANS_ANTI_PISTAGE").is_ok() {
            info!("protection anti-pistage : non appliquee (sonde)");
            return;
        }
        let Some(w) = webview.or(self.barre.as_ref()) else { return };
        let niveau = self.reglages.anti_pistage.as_str();
        match crate::moteur_ext::niveau_pistage(w, niveau) {
            Ok(()) => info!("protection anti-pistage : {niveau}"),
            Err(e) => alerte!("protection anti-pistage : refusee ({e})"),
        }
    }

    /// Reporte les reglages de nettoyage dans les drapeaux partages avec les gardes.
    pub(super) fn appliquer_nettoyage(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        self.nettoyage.0.store(self.reglages.nettoyer_adresses, Relaxed);
        self.nettoyage.1.store(self.reglages.garder_affiliation, Relaxed);
    }

    /// Relit l'état du réseau et met à jour le portier « tunnel obligatoire ».
    ///
    /// Au plus une lecture toutes les 5 s (une enumeration de cartes n'est pas gratuite et rien ne
    /// change a cette echelle), sauf `force` : au demarrage, quand le reglage bouge, et quand on
    /// demande « Réessayer ».
    pub(super) fn verifier_tunnel(&mut self, force: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        let now = maintenant_ms();
        if !force && now.saturating_sub(self.tunnel_verifie) < 5_000 {
            return;
        }
        self.tunnel_verifie = now;
        // Le tunnel de Trame d'abord : s'il tourne, il n'y a rien d'autre a chercher. Son nom dit
        // le moteur reellement employe — annoncer « WireGuard » a quelqu'un qui tourne en OpenVPN
        // ferait douter de ce qui est monte.
        let tunnel = match self.mandataire.as_ref() {
            Some(mandataire) if mandataire.en_service() => {
                let moteur = match self.tunnel_actif.as_ref() {
                    Some(crate::tunnel::Configuration::OpenVpn { .. }) => "OpenVPN",
                    _ => "WireGuard",
                };
                Some(format!("Tunnel intégré ({moteur})"))
            }
            // Le tunnel intégré est tombé et son fil le remonte : pastille rouge, portier fermé,
            // et la raison affichée. Un VPN de Windows n'y changerait rien (les pages passent par
            // le mandataire), donc on ne le cherche pas.
            Some(_) => None,
            None => crate::reseau::tunnel_actif(),
        };
        if let Some(mandataire) = self.mandataire.as_ref() {
            let erreur = if mandataire.en_service() { None } else { mandataire.erreur() };
            let tombe = erreur.is_some() && self.tunnel_erreur.is_none();
            let revenu = erreur.is_none() && self.tunnel_erreur.is_some() && tunnel.is_some();
            if erreur != self.tunnel_erreur && (erreur.is_some() || revenu) {
                self.tunnel_erreur = erreur.clone();
            }
            if tombe && !mandataire.a_deja_servi() {
                let raison = erreur.clone().unwrap_or_default();
                self.signaler(&format!("Tunnel : démarrage impossible ({raison}). Trame réessaie, rien ne sort en attendant"));
            } else if tombe {
                self.signaler("Tunnel coupé : Trame le remonte, rien ne sort en attendant");
            } else if revenu {
                self.signaler("Tunnel rétabli");
            }
        }
        let bloque = self.reglages.tunnel_oblige && tunnel.is_none();
        let change = tunnel != self.tunnel || bloque != self.tunnel_bloque.load(Relaxed);
        if tunnel != self.tunnel {
            match &tunnel {
                Some(nom) => info!("tunnel : {nom}"),
                None => info!("tunnel : aucun"),
            }
            self.tunnel = tunnel;
        }
        let bloquait = self.tunnel_bloque.swap(bloque, Relaxed);
        if change {
            self.pousser_etat();
        }
        // Le portier vient de se lever (reglage eteint, ou tunnel monte) : les onglets restes sur
        // la page du tunnel repartent d'eux-memes vers ce qu'ils voulaient ouvrir.
        if bloquait && !bloque {
            self.reprendre_pages_bloquees();
        }
    }

    /// Reprend les onglets restés sur la page du tunnel : chacun repart vers l'adresse qu'il
    /// voulait ouvrir. Sans cela il faudrait recliquer onglet par onglet après avoir monté le
    /// tunnel — et un onglet laissé sur une page d'attente ne se recharge pas tout seul.
    pub(super) fn reprendre_pages_bloquees(&mut self) {
        let a_reprendre: Vec<(TabId, String)> = self
            .session
            .onglets
            .iter()
            .filter_map(|o| urls::cible_page_tunnel(&o.url).map(|c| (o.id, c)))
            .collect();
        for (id, cible) in a_reprendre {
            info!("onglet {id} : reprise de {cible} (le portier ne bloque plus)");
            self.naviguer_dedans(id, cible);
        }
    }

    /// Ce portier refuse-t-il cette adresse ? (reglage allume, aucun tunnel, et l'adresse sort de
    /// la machine).
    pub(super) fn tunnel_bloque(&self, url: &str) -> bool {
        self.reglages.tunnel_oblige && self.tunnel.is_none() && !urls::interne_ou_locale(url)
    }

    /// L'adresse de la page qui explique le portier, avec l'adresse visée en paramètre : le bouton
    /// « Réessayer » la reprend pour ouvrir la page quand le tunnel est monté.
    pub(super) fn page_tunnel(&self, cible: &str) -> String {
        match url::Url::parse(PAGE_TUNNEL) {
            Ok(mut u) => {
                u.query_pairs_mut().append_pair("url", cible);
                // Sans configuration importée, la page le dit : « monte ton VPN » n'aide pas
                // quelqu'un qui n'a rien importé (constat de Clément, 2026-11-27).
                if self.tunnel_actif.is_none() {
                    u.query_pairs_mut().append_pair("sans", "1");
                }
                // Une configuration existe mais le tunnel n'a pas monté : la page de blocage dit
                // pourquoi, avec la phrase du moteur — sinon la cause reste dans le journal.
                if let Some(erreur) = self.tunnel_erreur.as_deref().filter(|e| !e.trim().is_empty()) {
                    u.query_pairs_mut().append_pair("erreur", erreur);
                }
                u.to_string()
            }
            Err(_) => PAGE_TUNNEL.to_string(),
        }
    }

    /// La teinte courante, pour ce qui ne lit pas les variables CSS (voir src/teinte.rs).
    pub(super) fn palette(&self) -> crate::teinte::Palette {
        crate::teinte::palette(&self.reglages.theme, self.teinte_site().as_deref())
    }

    /// Teinte dynamique : la couleur de l'onglet affiché. Celle que la page annonce si elle a
    /// une vraie teinte, sinon la couleur dominante de l'icône du site ; rien pour une page
    /// interne (la coquille garde alors l'aspect d'origine).
    pub(super) fn teinte_site(&self) -> Option<String> {
        let o = self.actif.and_then(|id| self.trouver(id))?;
        if o.interne() {
            return None;
        }
        o.couleur_page
            .clone()
            .filter(|c| crate::teinte::lisible(c).is_some())
            .or_else(|| o.couleur_icone_valable())
            .or_else(|| self.couleur_meme_icone(o))
    }

    /// La couleur déjà confirmée pour la même icône dans un autre onglet : six onglets YouTube
    /// n'ont pas à attendre chacun leurs deux lectures (Clément, 2026-12-12 : « le mode
    /// dynamique ne marche plus du tout » — il passait d'un onglet à l'autre en moins de 3 s).
    pub(super) fn couleur_meme_icone(&self, o: &Onglet) -> Option<String> {
        let favicon = o.favicon.as_ref()?;
        self.session
            .onglets
            .iter()
            .filter(|x| x.id != o.id && x.favicon.as_ref() == Some(favicon))
            .find_map(|x| x.couleur_icone_valable())
    }

    /// Le fond d'une webview avant qu'elle ne peigne : celui de la teinte, pas un bleu fixe.
    pub(super) fn couleur_fond(&self) -> (u8, u8, u8, u8) {
        crate::teinte::couleur_fond(&self.palette())
    }

    pub(super) fn creer_surface(&mut self, nom: &str, source: Source) -> Option<WebView> {
        let racine = self.racine_ui();
        let geo = self.geometrie_courante();
        let rect = if nom == "rail" { geo.rail } else { geo.barre };
        let proxy = self.proxy.clone();
        let racine_handler = racine.clone();
        let url = format!("trame://localhost/chrome.html?surface={nom}");
        let garde = self.garde_navigation(None);
        let mut contexte = verrou_contexte();
        let resultat = self
            .habiller(WebViewBuilder::new_with_web_context(&mut contexte))
            .with_url(url)
            .with_bounds(rect)
            .with_background_color(self.couleur_fond())
            .with_visible(true)
            .with_focused(false)
            .with_navigation_handler(garde)
            .with_initialization_script(AMORCE_UI)
            // Les touches travaillent aussi quand le clavier est dans le rail ou dans la barre :
            // sans cela, Ctrl+Maj+N (ou Ctrl+T) ne faisait rien apres un clic dans le rail, et
            // rien ne le disait (constate le 2026-11-23). Le script s'en tient aux touches dans
            // une surface — pas de defilement, pas d'apercu Alt+clic.
            .with_initialization_script(crate::jeton::poser(RACCOURCIS))
            // WebView2 peut adresser a une surface la fenetre d'un `chrome.tabs.create` (Joko,
            // apres un clic sur son icone dans la barre) : sans gestionnaire, la demande se
            // perdait sans trace (2026-12-14). Elle devient un onglet, et le journal le dit.
            .with_new_window_req_handler({
                let p_fenetre = self.proxy.clone();
                let nom = nom.to_string();
                move |url, _| {
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "surface {nom} : fenetre demandee -> onglet : {}",
                        urls::domaine_enregistrable(&url)
                    )));
                    if url.starts_with("http://") || url.starts_with("https://") {
                        let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre { onglet: 0, url });
                    }
                    NewWindowResponse::Deny
                }
            })
            .with_custom_protocol("trame".to_string(), move |_id, req| {
                protocol::repondre(&racine_handler, &req.uri().to_string())
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::Ipc {
                    source,
                    corps: req.body().clone(),
                    origine: req.uri().to_string(),
                });
            })
            .build_as_child(&self.window);
        match resultat {
            Ok(w) => {
                info!(
                    "surface {nom} creee, bounds demandes {:?} / reels {:?}",
                    rect,
                    w.bounds().ok()
                );
                crate::moteur_ext::surveiller_moteur(&w, self.proxy.clone(), nom == "rail");
                Some(w)
            }
            Err(e) => {
                alerte!("surface {nom} : creation impossible ({e})");
                None
            }
        }
    }

    pub(super) fn creer_vue_trame(&mut self) -> Option<WebView> {
        let racine_handler = self.racine_ui();
        let geo = self.geometrie_courante();
        let proxy = self.proxy.clone();
        let garde = self.garde_navigation(None);
        let mut contexte = verrou_contexte();
        let resultat = self
            .habiller(WebViewBuilder::new_with_web_context(&mut contexte))
            .with_url("trame://localhost/trame.html")
            .with_bounds(geo.contenu)
            .with_background_color(self.couleur_fond())
            .with_visible(false)
            .with_focused(false)
            .with_navigation_handler(garde)
            // Meme raison que les surfaces : une fenetre d'extension ne doit pas s'y perdre.
            .with_new_window_req_handler({
                let p_fenetre = self.proxy.clone();
                move |url, _| {
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "vue trame : fenetre demandee -> onglet : {}",
                        urls::domaine_enregistrable(&url)
                    )));
                    if url.starts_with("http://") || url.starts_with("https://") {
                        let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre { onglet: 0, url });
                    }
                    NewWindowResponse::Deny
                }
            })
            .with_custom_protocol("trame".to_string(), move |_id, req| {
                protocol::repondre(&racine_handler, &req.uri().to_string())
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::Ipc {
                    source: Source::Vue,
                    corps: req.body().clone(),
                    origine: req.uri().to_string(),
                });
            })
            .build_as_child(&self.window);
        match resultat {
            Ok(w) => Some(w),
            Err(e) => {
                alerte!("vue trame : creation impossible ({e})");
                None
            }
        }
    }

    pub(super) fn creer_onglet_webview(&mut self, id: TabId) -> Option<WebView> {
        let onglet = self.trouver(id)?.clone();
        // La pastille video prend la teinte du moment ; un onglet reveille la reprend a jour.
        let palette_onglet = self.palette();
        let geo = self.geometrie_courante();
        let racine = self.racine_ui();
        let visible = self.actif == Some(id) && !self.vue_trame;
        let url = if onglet.url.is_empty() {
            urls::NOUVEL_ONGLET.to_string()
        } else {
            self.adresse_propre(onglet.url.clone())
        };

        let racine_handler = racine.clone();
        let p_titre = self.proxy.clone();
        let p_charge = self.proxy.clone();
        let p_ipc = self.proxy.clone();
        let p_fenetre = self.proxy.clone();
        let autorisees = self.fenetres_autorisees.clone();
        let geste_extension = self.geste_extension.clone();

        // Ce garde sert UN onglet : c'est lui qui sera montre sur la page du tunnel si un site
        // est refuse (un onglet laisse noir ne se recharge pas tout seul).
        let garde = self.garde_navigation(Some(id));
        // Un fil cloisonne a son propre profil WebView2 : connexions et extensions a part.
        let cloison = self.cloison_du_fil(onglet.fil);
        let mut contexte = verrou_contexte();
        let builder = self.habiller(WebViewBuilder::new_with_web_context(&mut contexte));
        let builder = match &cloison {
            Some(c) => {
                use wry::WebViewBuilderExtWindows;
                builder.with_profile_name(c.profil.clone())
            }
            None => builder,
        };
        // Une page web n'est PAS donnee a la creation : l'onglet nait vide (`about:blank`), est
        // entierement mis en place (style, empilement, interception, extensions de cloison), et
        // la page n'est chargee qu'ensuite (`reveiller`). Constate sur le profil reel (Amazon le
        // 2026-11-21, YouTube le 2026-11-22) : une page chargee pendant la creation restait
        // inerte, et un rechargement (F5) la reparait toujours — le rechargement, lui, se fait
        // dans un onglet deja etabli. C'est l'ordre que l'on reproduit ici.
        let web = url.starts_with("http://") || url.starts_with("https://");
        if web {
            self.navigation_differee.insert(id, url.clone());
        }
        let builder = builder
            .with_url(if web { "about:blank".to_string() } else { url })
            .with_bounds(geo.contenu)
            .with_visible(visible)
            .with_focused(false)
            // Un onglet de contenu montre un site : blanc en canevas, comme Chrome (voir `TOILE`).
            .with_background_color(TOILE)
            .with_devtools(true)
            .with_navigation_handler(garde);
        // Sondes de diagnostic (comparaison) : `TRAME_SANS_AMORCE` n'injecte pas les scripts de
        // Trame ; `TRAME_SANS_PROTOCOLE` n'installe pas le protocole interne sur l'onglet.
        let builder = if std::env::var("TRAME_SANS_AMORCE").is_ok() {
            builder
        } else {
            builder.with_initialization_script(format!(
                "{}\n{}\n{}",
                extensions::AMORCE,
                crate::jeton::poser(RACCOURCIS),
                extensions::script_de_debut(&self.extensions)
            ))
            .with_initialization_script(AJUSTER)
            // Aussi dans les cadres : un lecteur YouTube integre a un autre site doit avoir sa
            // pastille (`with_initialization_script` ne vise que la page principale).
            .with_initialization_script_for_main_only(crate::teinte::injecter(INCRUSTATION, &palette_onglet), false)
            // Aussi dans les cadres : le champ de carte d'un paiement est le cadre d'un autre site.
            .with_initialization_script_for_main_only(FENETRES_POST, false)
        };
        let builder = if std::env::var("TRAME_SANS_PROTOCOLE").is_ok() {
            builder
        } else {
            builder.with_custom_protocol("trame".to_string(), move |_id, req| {
                protocol::repondre(&racine_handler, &req.uri().to_string())
            })
        };
        let resultat = builder
            .with_document_title_changed_handler(move |titre| {
                let _ = p_titre.send_event(UserEvent::Titre { onglet: id, titre });
            })
            .with_on_page_load_handler(move |evenement, url| {
                let termine = matches!(evenement, wry::PageLoadEvent::Finished);
                let _ = p_charge.send_event(UserEvent::Chargement {
                    onglet: id,
                    termine,
                    url,
                });
            })
            .with_new_window_req_handler(move |url, f| {
                // Fenetre AUTORISEE par l'utilisateur (2026-12-13) : une extension qui ouvre une
                // fenetre depuis la page est indistinguable d'une pub pour WebView2, donc c'est lui
                // qui l'autorise, une fois, depuis le toast. Sans ce test, Joko n'affichait plus
                // rien : sa fenetre part de la page, sans taille.
                if fenetre_autorisee(&url, &autorisees) {
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "onglet {id} : fenetre autorisee pour ce site -> accordee : {}",
                        urls::domaine_enregistrable(&url)
                    )));
                    return NewWindowResponse::Allow;
                }
                // Juste apres un clic sur l'icone d'une extension (ou son installation), la
                // fenetre vient d'elle (`chrome.tabs.create`) : elle devient un onglet de Trame,
                // comme dans Chrome. Joko non connectee y ouvre sa page de connexion.
                if fenetre_geste_extension(&url, &geste_extension) {
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "onglet {id} : fenetre demandee par une extension apres un geste -> onglet : {}",
                        urls::domaine_enregistrable(&url)
                    )));
                    let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre { onglet: 0, url });
                    return NewWindowResponse::Deny;
                }
                if url.starts_with("chrome-extension:") {
                    let fenetre = fenetre_extension(&url, f.size.is_some());
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "nouvelle fenetre d'extension (taille {:?}) -> {} : {url}",
                        f.size,
                        if fenetre { "fenetre" } else { "onglet" }
                    )));
                    if fenetre {
                        return NewWindowResponse::Allow;
                    }
                }
                if let Some(geste) = fenetre_post(&url) {
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "onglet {id} : fenetre demandee par un formulaire POST {} -> accordee : {}",
                        if geste { "apres un geste" } else { "sans geste" },
                        urls::domaine_enregistrable(&url)
                    )));
                    return NewWindowResponse::Allow;
                }
                if fenetre_de_page(&url, f.size.is_some()) {
                    let _ = p_fenetre.send_event(UserEvent::Log(format!(
                        "onglet {id} : fenetre surgissante demandee avec une taille {:?} -> accordee : {}",
                        f.size,
                        if url.is_empty() { "(sans adresse)".to_string() } else { urls::domaine_enregistrable(&url) }
                    )));
                    return NewWindowResponse::Allow;
                }
                let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre { onglet: id, url });
                NewWindowResponse::Deny
            })
            // Telechargements : branches apres la creation (`telechargements::brancher`),
            // directement sur le moteur, pour la progression, la pause et l'annulation.
            .with_ipc_handler(move |req| {
                let _ = p_ipc.send_event(UserEvent::Ipc {
                    source: Source::Onglet(id),
                    corps: req.body().clone(),
                    origine: req.uri().to_string(),
                });
            })
            .build_as_child(&self.window);

        match resultat {
            Ok(w) => {
                // Un onglet reveille doit retrouver le zoom qu'il avait : sinon le confort de
                // lecture se perd a chaque mise en veille.
                if let Some(facteur) = self.zooms.get(&id) {
                    let _ = w.zoom(*facteur);
                }
                // De meme pour le son coupe : un onglet muet le reste apres la veille.
                if self.muets.contains(&id) {
                    crate::moteur_ext::regler_muet(&w, true);
                }
                let site = self.trouver(id).map(|o| o.domaine()).unwrap_or_default();
                if let Err(e) = crate::moteur_ext::suivre_plein_ecran(&w, self.proxy.clone(), id) {
                    alerte!("onglet {id} : suivi du plein ecran impossible ({e})");
                }
                if let Err(e) = crate::telechargements::brancher(&w, self.proxy.clone(), id, site, self.dossier_dl.clone()) {
                    alerte!("onglet {id} : suivi des telechargements impossible ({e})");
                }
                // Adresses nettoyees au niveau reseau (liens suivis par la page, redirections).
                // `TRAME_SANS_INTERCEPTION` (diagnostic) : ne pas l'installer, pour comparer.
                let interception = std::env::var("TRAME_SANS_INTERCEPTION").is_err();
                if !interception {
                    info!("onglet {id} : interception reseau desactivee (sonde)");
                } else if let Err(e) = crate::moteur_ext::intercepter_pistage(
                    &w,
                    self.nettoyage.clone(),
                    self.blocage.avec_filtres(extensions::filtres_bloquer(&self.extensions)),
                    self.proxy.clone(),
                    id,
                ) {
                    alerte!("onglet {id} : interception du pistage impossible ({e})");
                }
                if let Some(c) = &cloison {
                    drop(contexte);
                    self.aligner_cloison_sur(&w, c);
                    self.appliquer_anti_pistage(Some(&w));
                }
                Some(w)
            }
            Err(e) => {
                alerte!("onglet {id} : webview impossible ({e})");
                None
            }
        }
    }

    pub(super) fn restaurer_maintenant(&mut self) {
        self.restaure = true;
        self.jalon("restauration des onglets");
        self.restaurer();
        self.pousser_etat();
    }

    pub(super) fn restaurer(&mut self) {
        // Une page `chrome-extension://` ne doit pas etre l'onglet actif au demarrage :
        // l'installation des extensions est asynchrone, et la page se chargerait avant
        // qu'elles existent (ERR_INVALID_URL). Elle se rouvre tres bien plus tard.
        let est_extension = |o: &Onglet| o.url.starts_with("chrome-extension:");
        let cible = self
            .session
            .actif
            .filter(|id| {
                self.trouver(*id)
                    .map(|o| !est_extension(o) && !urls::interne_chromium(&o.url))
                    .unwrap_or(false)
            })
            .or_else(|| {
                self.session
                    .onglets
                    .iter()
                    .find(|o| !est_extension(o) && !urls::interne_chromium(&o.url))
                    .map(|o| o.id)
            })
            .or_else(|| self.session.onglets.first().map(|o| o.id));
        // Une adresse interne gardee en session (elle a pu y entrer avant ce garde-fou) est
        // remplacee par l'accueil : sinon l'onglet se restaure sur une page morte.
        let mut remplacees = 0usize;
        for o in self.session.onglets.iter_mut() {
            if urls::interne_chromium(&o.url) {
                info!("onglet {} restaure sur l'accueil (adresse interne {})", o.id, o.url);
                o.url = urls::NOUVEL_ONGLET.to_string();
                o.titre = String::new();
                remplacees += 1;
            }
        }
        if remplacees > 0 {
            self.marquer_modifie();
        }
        if let Some(id) = cible {
            self.activer(id);
        }
        // Les titres viennent de la session : l'evenement de titre ne changera rien, donc
        // les noms automatiques doivent etre recalcules ici (sinon un fil garde le nom
        // qu'il avait a sa creation, par exemple « Localhost »).
        self.renommer_fils_auto();
        self.pousser_etat();
    }
}
