//! Événements du moteur et de la fenêtre (UserEvent).
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- evenements

    pub fn traiter(&mut self, evenement: UserEvent) {
        // Moteur arrete : il n'y a plus de page a piloter, et rien ne doit modifier la session
        // qui vient d'etre ecrite. Seule compte la relance, au battement.
        if self.moteur_perdu.is_some() {
            match evenement {
                UserEvent::Tick => self.relancer_apres_moteur(maintenant_ms()),
                UserEvent::MoteurAbandon => self.quitter = true,
                _ => {}
            }
            return;
        }
        match evenement {
            UserEvent::Ipc { source, corps, origine } => self.traiter_ipc(source, &corps, &origine),
            // MCP : lecture seule, repondue sur le fil principal (voir `app/mcp.rs`).
            UserEvent::Mcp { demande, repondre } => self.serviteur_mcp(demande, repondre),
            UserEvent::McpTexte { id, brut } => self.mcp_texte_recu(id, brut),
            UserEvent::Lecture { onglet, url, valeur } => self.lecture_recue(onglet, url, valeur),
            UserEvent::LecturesTrouvees { rid, items } => self.lectures_trouvees(rid, items),
            UserEvent::GuetCharge { id } => self.guet_charge(id),
            UserEvent::Script { source, js } => self.eval_sur(source, &js),
            UserEvent::GuetLu { id, texte } => self.guet_lu(id, texte),
            UserEvent::GuetPose { onglet, selecteur, texte } => self.guet_pose(onglet, selecteur, texte),
            UserEvent::Tick => {
                if !self.restaure {
                    if maintenant_ms().saturating_sub(self.demarrage_ms) < 3_000 {
                        return;
                    }
                    alerte!("moteur d'extensions : pas de reponse en 3 s, les onglets s'ouvrent quand meme");
                    self.restaurer_maintenant();
                }
                self.tick();
                self.mcp_nettoyer();
                self.suivre_le_son();
                self.suivre_telechargements();
                // Portier « tunnel obligatoire » : l'etat du reseau se relit au battement (au plus
                // une fois toutes les 5 s), pour que le blocage s'arrete des que le tunnel monte.
                self.verifier_tunnel(false);
                // Compte rendu d'une restauration faite au demarrage : la barre existe
                // desormais, donc le message peut s'afficher autrement que dans le journal.
                if let Some(message) = self.message_restauration.take() {
                    self.signaler(&message);
                }
                // Sonde de diagnostic : `TRAME_EXT_ETAT=<id>` (ou `<id>=off`) allume ou coupe une
                // extension au premier battement. Elle sert a verifier que le choix part bien
                // dans `reglages.json` et se relit au demarrage suivant.
                if let Some((id, actif)) = self.ext_etat_demande.take() {
                    self.basculer_extension(&id, actif);
                }
                // Sonde de diagnostic : `TRAME_PANNEAU=<id>` ouvre la popup d'une extension
                // au premier battement. Elle sert a eprouver le panneau sans souris, une
                // verification visuelle au pixel pres etant trompeuse.
                if let Some(id) = self.panneau_demande.take() {
                    self.ouvrir_popup_extension(&id);
                }
                // Sonde de diagnostic : `TRAME_NAV=<adresse>` navigue l'onglet actif au premier
                // battement. Elle sert a eprouver les garde-fous d'adresse sans souris.
                if let Some(adresse) = self.nav_demandee.take() {
                    self.naviguer_actif(&adresse);
                }
                // Sonde de diagnostic : `TRAME_ZOOM=1.3` applique un zoom au premier battement.
                if let Some(facteur) = self.zoom_demande.take() {
                    if let Some(id) = self.actif {
                        self.appliquer_zoom(id, facteur);
                    }
                }
                // Sonde de diagnostic : `TRAME_CRX=<chemin>` installe un paquet local.
                if let Some(chemin) = self.crx_demande.take() {
                    self.lancer_installation(installation::Demande::Fichier {
                        chemin: Some(PathBuf::from(chemin)),
                        source: "fichier".into(),
                    });
                }
                // Sonde de diagnostic : `TRAME_EXT=<identifiant>` installe depuis le magasin.
                if let Some(identifiant) = self.ext_demande.take() {
                    self.installer_extension_magasin(&identifiant);
                }
                // Ce que le moteur a reellement charge : wry ajoute les extensions de facon
                // asynchrone au demarrage, on interroge donc le moteur une fois installe.
                // Fenetre d'extension ouverte : on mesure son contenu a chaque battement (elle
                // change de taille en naviguant entre ses vues), et le panneau l'epouse.
                if self.zap_ouvert && self.panneau_extension.is_some() {
                    if let Some(w) = &self.zap {
                        let proxy = self.proxy.clone();
                        let _ = w.evaluate_script_with_callback(MESURE_POPUP, move |brut| {
                            let v: Value = serde_json::from_str(&brut)
                                .ok()
                                .and_then(|t: Value| t.as_str().and_then(|s| serde_json::from_str(s).ok()).or(Some(t)))
                                .unwrap_or(Value::Null);
                            if let (Some(l), Some(h)) = (v[0].as_f64(), v[1].as_f64()) {
                                if l > 0.0 && h > 0.0 {
                                    let _ = proxy.send_event(UserEvent::TaillePopup { largeur: l, hauteur: h });
                                }
                            }
                        });
                    }
                }
                // Sonde `TRAME_SONDE_JS=<script>` (diagnostic) : execute un script dans l'onglet actif
                // 15 s apres le demarrage et journalise son resultat — mesurer une page sans la
                // regarder (fenetre cachee, aucun focus pris).
                if let Ok(js) = std::env::var("TRAME_SONDE_JS") {
                    if !self.sonde_js_faite && maintenant_ms().saturating_sub(self.demarrage_ms) > 15_000 {
                        self.sonde_js_faite = true;
                        if let Some(w) = self.actif.and_then(|a| self.webviews.get(&a)) {
                            let proxy = self.proxy.clone();
                            let _ = w.evaluate_script_with_callback(&js, move |r| {
                                let _ = proxy.send_event(UserEvent::Log(format!("sonde js : {r}")));
                            });
                        }
                    }
                }
                // Sonde `TRAME_APERCU=<adresse>` (diagnostic) : ouvre un coup d'oeil sans souris.
                if let Ok(url) = std::env::var("TRAME_APERCU") {
                    if !self.apercu_sonde_fait && maintenant_ms().saturating_sub(self.demarrage_ms) > 5_000 {
                        self.apercu_sonde_fait = true;
                        self.ouvrir_apercu(&url);
                    }
                }
                // Sonde `TRAME_MENU` (diagnostic) : ouvre le menu des extensions sans souris ni
                // focus, pour eprouver la superposition et l'ombre sans voler le premier plan.
                if std::env::var("TRAME_MENU").is_ok()
                    && !self.menu_sonde_fait
                    && maintenant_ms().saturating_sub(self.demarrage_ms) > 5_000
                {
                    self.menu_sonde_fait = true;
                    if let Some(b) = &self.barre {
                        let _ = b.evaluate_script("document.getElementById('btn-ext').click()");
                    }
                }
                // Sonde `TRAME_REVEILLER` : reveiller tous les onglets (dans la limite du
                // budget), pour mesurer la memoire d'une session chargee.
                if std::mem::take(&mut self.reveil_demande) {
                    let ids: Vec<TabId> = self
                        .session
                        .onglets
                        .iter()
                        .filter(|o| !o.eveille)
                        .map(|o| o.id)
                        .collect();
                    for id in ids {
                        self.reveiller(id);
                    }
                    info!("sonde : {} onglet(s) reveille(s)", self.webviews.len());
                    self.pousser_etat();
                }
                // Sonde `TRAME_EXT_CHROME` : une fois le moteur pret, on eteint ; le rallumage
                // suit la confirmation de l'extinction (voir `bilan_moteur`).
                if self.moteur_extensions.is_some() {
                    if let Some((id, 0)) = self.sonde_chrome.clone() {
                        self.sonde_chrome = Some((id.clone(), 1));
                        self.desactiver_chrome(&id);
                    }
                }
                if !self.moteur_interroge && self.barre.is_some() {
                    let ecoule = maintenant_ms().saturating_sub(self.demarrage_ms);
                    if ecoule > 2500 {
                        self.moteur_interroge = true;
                        self.interroger_moteur();
                    }
                }
            }
            UserEvent::Memoire(mesure) => self.memoire(mesure),
            UserEvent::Titre { onglet, titre } => {
                // Un site a page unique (YouTube…) change d'adresse sans recharger : seul le
                // titre le signale. On relit donc l'adresse reelle a chaque titre.
                if self.actualiser_adresse(onglet) {
                    self.marquer_modifie();
                    self.pousser_etat();
                }
                if let Some(o) = self.onglet_mut(onglet) {
                    if o.titre != titre {
                        o.titre = titre;
                        // Le nom d'un fil suit les titres : sans cela, un fil ouvert sur une
                        // page interne resterait nomme d'apres elle (« Localhost »).
                        self.renommer_fils_auto();
                        self.marquer_modifie();
                        self.pousser_etat();
                    }
                }
            }
            UserEvent::Chargement {
                onglet,
                termine,
                url,
            } => self.sur_chargement(onglet, termine, url),
            UserEvent::Icone { onglet, url } => {
                if let Some(o) = self.onglet_mut(onglet) {
                    if o.favicon.as_deref() != Some(url.as_str()) {
                        o.favicon = if url.is_empty() { None } else { Some(url) };
                        // Nouvelle icône : la couleur tirée de l'ancienne ne vaut plus.
                        o.couleur_icone = None;
                        o.couleur_icone_source = None;
                        self.pousser_etat();
                    }
                }
                self.capturer_icone_si_utile(onglet);
            }
            UserEvent::IconeImage { onglet, donnees, couleur } => {
                // Teinte dynamique : la couleur de l'icône est gardée par onglet, même hors du
                // mode dynamique (elle sert dès qu'on le choisit).
                // Seulement pour l'onglet AFFICHÉ, demandé et reçu affiché (`icone_pour_couleur`) :
                // interrogé sur un onglet caché, le moteur a rendu l'icône d'un autre site (un
                // même rouge sur viainvest, AliExpress et Réglages chez Clément, 2026-12-12).
                let demande_affiche = self.icone_pour_couleur.borrow_mut().remove(&onglet);
                let affiche = demande_affiche && self.actif == Some(onglet);
                if demande_affiche {
                    info!(
                        "teinte : icone de l'onglet {onglet} ({}) -> {} ({} octets)",
                        self.trouver(onglet).and_then(|o| o.favicon.clone()).map(|f| urls::affichage_court(&f)).unwrap_or_default(),
                        couleur.as_deref().unwrap_or("aucune couleur"),
                        donnees.len()
                    );
                }
                // L'image générique de WebView2 est la même pour tous les sites : vue pour une autre
                // icône, elle est écartée (elle ne compte même pas comme lecture).
                let favicon = self.trouver(onglet).and_then(|o| o.favicon.clone()).unwrap_or_default();
                let generique = {
                    let mut vues = self.images_icones.borrow_mut();
                    match vues.get(&donnees) {
                        Some(f) => *f != favicon,
                        None => {
                            vues.insert(donnees.clone(), favicon.clone());
                            false
                        }
                    }
                };
                if generique {
                    info!("icone de l'onglet {onglet} : image generique ecartee ({} car.)", donnees.len());
                    if let Some((oid, _, _, _, precedente)) = self.relecture_icone.as_mut() {
                        if *oid == onglet {
                            *precedente = None;
                        }
                    }
                    if let Some(e) = self.icone_carnet.borrow_mut().get_mut(&onglet) {
                        e.0.clear();
                    }
                    return;
                }
                let pousser = affiche && self.reglages.theme == "dynamique";
                let mut change = false;
                // Deux lectures de suite, même image : c'est la vraie icône (la première lecture
                // rend une image générique). Sinon, on garde celle-ci pour la comparer à la suivante.
                let confirmee = match self.relecture_icone.as_mut() {
                    Some((oid, _, _, _, precedente)) if *oid == onglet && affiche => {
                        let ok = precedente.as_deref() == Some(donnees.as_str());
                        *precedente = Some(donnees.clone());
                        ok
                    }
                    _ => false,
                };
                // Une couleur trouvée clôt les relectures ; une image confirmée SANS couleur (icône
                // grise… ou image générique pas encore démasquée) laisse les lectures restantes.
                if confirmee && couleur.is_some() {
                    if let Some((_, _, lectures, _, _)) = self.relecture_icone.as_mut() {
                        *lectures = u8::MAX; // plus rien à relire pour cette icône
                    }
                }
                if let Some(o) = self.onglet_mut(onglet).filter(|o| confirmee && !o.interne()) {
                    if couleur.is_some() && (o.couleur_icone != couleur || o.couleur_icone_source != o.favicon) {
                        o.couleur_icone = couleur;
                        o.couleur_icone_source = o.favicon.clone();
                        change = true;
                    }
                }
                if change {
                    self.marquer_modifie();
                    if pousser {
                        self.pousser_etat();
                    }
                }
                // Accès rapides et favoris : l'image n'est gardée que confirmée — deux lectures de
                // suite identiques (lecture du carnet), ou celle que la teinte vient de confirmer.
                let carnet_confirme = {
                    let mut lectures = self.icone_carnet.borrow_mut();
                    match lectures.get_mut(&onglet) {
                        Some(e) if e.0 == donnees => {
                            lectures.remove(&onglet);
                            true
                        }
                        Some(e) => {
                            e.0 = donnees.clone();
                            false
                        }
                        None => false,
                    }
                };
                if carnet_confirme || confirmee {
                    self.icone_carnet.borrow_mut().remove(&onglet);
                    self.icone_capturee(onglet, donnees);
                }
            }
            UserEvent::CookiesEffaces { onglet, site, nombre, erreur } => self.cookies_effaces(onglet, &site, nombre, erreur),
            UserEvent::ZapApercu { cle, octets } => self.zap_apercu_recu(cle, octets),
            UserEvent::PleinEcran { onglet, actif } => self.sur_plein_ecran(onglet, actif),
            UserEvent::NouvelleFenetre { onglet, url } if url.starts_with(extensions_chrome::ADRESSE_ONGLET_EXTENSION) => {
                // `chrome.tabs.create` d'une extension (adaptateur v3) : un vrai onglet, de fond si
                // elle l'a demandé (Joko ouvre ainsi le lien d'affiliation à l'activation du
                // cashback, 2026-12-14). Sans le bon secret, rien : une page ne s'en sert pas.
                let secret = extensions_chrome::secret_onglets(&self.dossiers_extensions_chrome().active);
                match extensions_chrome::onglet_d_extension(&url, &secret) {
                    Some((adresse, actif)) => {
                        info!(
                            "onglet demande par une extension ({}) : {}",
                            if actif { "premier plan" } else { "fond" },
                            urls::domaine_enregistrable(&adresse)
                        );
                        let parent = (onglet != 0).then_some(onglet).or(self.actif);
                        self.ouvrir_onglet_mode(adresse, Declencheur::Lien, parent, None, actif);
                    }
                    None => alerte!("onglet {onglet} : adresse d'onglet d'extension mal signee, ignoree"),
                }
            }
            UserEvent::NouvelleFenetre { onglet, url } => {
                // Une fenêtre demandée SANS adresse (`window.open()` ou `about:blank`) ne donne pas
                // un onglet : le site voulait écrire dedans, et Trame a refusé la fenêtre — il ne
                // restait donc qu'un onglet blanc, c'est-à-dire un onglet de plus sans raison.
                // Constat de Clément, 2026-11-26 : un résultat de recherche Google lui créait un
                // onglet de trop. Le site, lui, retombe sur la navigation de la page courante.
                if url.trim().is_empty() || url.trim() == "about:blank" {
                    info!("onglet {onglet} : fenêtre demandée sans adresse — aucun onglet créé");
                } else {
                    let url = urls::normaliser_avec(&url, &self.reglages.moteur);
                    // Une fenêtre demandée AVEC adresse ne crée pas d'onglet non plus : elle
                    // s'ouvre dans l'onglet d'où vient la demande. Trame refuse la fenêtre
                    // (`Deny`), et beaucoup de sites retombent alors sur la navigation de la page
                    // courante : en ouvrant EN PLUS un onglet, on obtenait deux pages identiques,
                    // celle d'origine ayant même le bon historique. Constat de Clément, 2026-11-26
                    // (deux onglets pour le même article depuis une recherche Google).
                    match self.trouver(onglet).map(|o| o.url.clone()) {
                        // Vers un AUTRE site : c'est le « popunder » des pubs (premier clic dans
                        // un lecteur vidéo, souvent depuis un cadre d'un autre domaine). Le charger
                        // dans l'onglet remplacait la page de l'épisode par la pub : constaté sur
                        // anime-sama.to (lecteur VOE) le 2026-12-07. Chrome l'aurait ouverte à
                        // part ; Trame la bloque et propose de l'ouvrir à côté. Les vrais liens
                        // vers un autre site ne passent pas par ici : ils sont décidés au clic
                        // (`lienACote`, 0.4.97).
                        Some(adresse) if surgissante_autre_site(&adresse, &url) => {
                            let domaine = urls::domaine_enregistrable(&url);
                            info!(
                                "onglet {onglet} : fenêtre surgissante vers un autre site bloquée : {domaine}"
                            );
                            self.surgissante_bloquee = Some((onglet, url.clone()));
                            // Deux boutons (2026-12-13) : ouvrir une fois, ou autoriser le site.
                            // Une extension qui ouvre une fenetre depuis la page est
                            // indistinguable d'un popunder pour WebView2 — Joko n'affichait plus
                            // rien pour cette raison —, donc c'est l'utilisateur qui tranche.
                            self.signaler_avec_deux_actions(
                                &format!("Fenêtre surgissante bloquée : {domaine}"),
                                ("Ouvrir à côté", "surgissanteOuvrir"),
                                ("Toujours autoriser", "fenetreAutoriser"),
                            );
                        }
                        Some(_) => {
                            self.naviguer_dedans(onglet, url);
                        }
                        // Depuis le panneau de droite (popup d'extension) ou la vue trame, il n'y
                        // a pas d'onglet d'origine : la seule place possible est un onglet.
                        None => {
                            self.ouvrir_onglet(url, Declencheur::Lien, None);
                        }
                    }
                }
            }
            UserEvent::EpingleHorsSite { onglet, url } => {
                // L'epingle garde son site (choix de Clement, 2026-12-13) : l'adresse refusee
                // part dans un onglet NORMAL, sinon le clic serait perdu. On le dit une fois,
                // parce que la page ne bouge pas et que ca surprend.
                info!(
                    "onglet {onglet} : epingle, hors de son site -> nouvel onglet ({})",
                    urls::affichage_court(&url)
                );
                self.signaler("Onglet épinglé : le lien s'ouvre dans un nouvel onglet, l'épinglé garde son site.");
                self.ouvrir_onglet(url, Declencheur::Lien, None);
            }
            UserEvent::Log(ligne) => info!("{ligne}"),
            UserEvent::CacherDiffere(ids) => self.cacher_differe(ids),
            UserEvent::MoteurArrete { code } => self.sur_moteur_arrete(code),
            UserEvent::MoteurAbandon => {}
            UserEvent::Installation { libelle, issue } => self.fin_installation(libelle, issue),
            UserEvent::Sauvegarde(issue) => self.fin_sauvegarde(issue),
            UserEvent::MajTelechargee { chemin, version } => self.maj_telechargee(chemin, version),
            UserEvent::TaillePopup { largeur, hauteur } => {
                // Une fenetre d'action de Chrome va de 25 a 800 px de large, 25 a 600 de haut.
                // Mais une mesure PLUS PETITE qu'une popup plausible n'est pas une popup minuscule :
                // c'est une page qui n'a pas encore de mise en page (body a 0 x 0). La ramener a
                // 120 x 80 donnait une lame invisible — Joko (v2.2.9) n'affichait plus rien, mesure
                // du 2026-12-13 (16 x 16 rapportes). On garde donc la taille courante, et on le dit.
                if largeur < 100.0 || hauteur < 80.0 {
                    if self.panneau_extension.is_some() {
                        info!("popup d'extension : taille non mesurable ({largeur} x {hauteur}), taille gardee");
                    }
                } else {
                    let taille = (largeur.clamp(120.0, 800.0), hauteur.clamp(80.0, 600.0));
                    let change = self
                        .popup_taille
                        .map(|(l, h)| (l - taille.0).abs() > 2.0 || (h - taille.1).abs() > 2.0)
                        .unwrap_or(true);
                    if change && self.panneau_extension.is_some() {
                        self.popup_taille = Some(taille);
                        self.appliquer_geometrie();
                    }
                }
            }
            UserEvent::CloisonAlignee {
                profil,
                ajoutees,
                retirees,
            } => {
                info!("cloison {profil} : {ajoutees} extension(s) ajoutee(s), {retirees} retiree(s)");
                if ajoutees + retirees > 0 {
                    // Un script de contenu ne s'injecte qu'au chargement : on recharge ce qui
                    // se voit de cette cloison (l'onglet affiche, la popup ouverte).
                    let fil_actif = self.actif.and_then(|a| self.trouver(a)).map(|o| o.fil);
                    let dans_cloison = fil_actif
                        .and_then(|f| self.cloison_du_fil(f))
                        .map(|c| c.profil == profil)
                        .unwrap_or(false);
                    if dans_cloison {
                        self.recharger_page_active();
                    }
                    if self.zap_profil.as_deref() == Some(profil.as_str()) {
                        if let Some(w) = &self.zap {
                            let _ = w.reload();
                        }
                    }
                }
            }
            UserEvent::MoteurBilan(bilan) => self.bilan_moteur(bilan),
            UserEvent::MoteurListe(chargees) => {
                let resume = chargees
                    .iter()
                    .map(|c| format!("{} ({})", c.nom, if c.active { "active" } else { "eteinte" }))
                    .collect::<Vec<_>>()
                    .join(", ");
                info!("moteur d'extensions : {} chargee(s) — {resume}", chargees.len());
                self.jalon("le moteur a repondu (extensions)");
                if !self.extensions_alignees {
                    self.extensions_alignees = true;
                    self.aligner_extensions_au_demarrage(&chargees);
                }
                if !self.restaure {
                    self.restaurer_maintenant();
                }
                self.moteur_extensions =
                    Some(chargees.into_iter().map(|c| (c.id, c.active)).collect());
                self.pousser_etat();
            }
            UserEvent::ParDefaut(oui) => {
                if self.par_defaut != Some(oui) {
                    info!("navigateur par defaut de Windows : {}", if oui { "Trame" } else { "un autre" });
                    self.par_defaut = Some(oui);
                    self.pousser_etat();
                }
            }
            UserEvent::ApercuAdresse(url) => {
                if self.apercu.is_some() && (url.starts_with("http://") || url.starts_with("https://")) {
                    self.apercu_url = url;
                }
            }
            UserEvent::PauseOnglet { onglet, faite } => {
                if faite && self.webviews.contains_key(&onglet) {
                    info!("onglet {onglet} : en pause (cache depuis {} min)", pause_apres_ms() / 60_000);
                    self.en_pause.insert(onglet);
                } else {
                    info!("onglet {onglet} : pause refusee par le moteur");
                }
            }
            UserEvent::AdresseNettoyee { onglet, origine, propre } => {
                // La requete sale a ete remplacee par une redirection vers `propre`, avant envoi.
                let retires = origine.len().saturating_sub(propre.len());
                info!("onglet {onglet} : adresse nettoyee ({retires} caracteres de pistage retires)");
                self.adresses_nettoyees = self.adresses_nettoyees.saturating_add(1);
            }
            UserEvent::AdresseBloquee { onglet, adresse } => {
                self.adresses_bloquees = self.adresses_bloquees.saturating_add(1);
                // Une ligne par hote et par onglet suffit au journal.
                let hote = url::Url::parse(&adresse)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| format!("{h}{}", u.path())))
                    .unwrap_or_default();
                if self.blocages_journalises.insert((onglet, hote.clone())) {
                    info!("onglet {onglet} : adresse bloquee {}", urls::affichage_court(&hote));
                }
            }
            UserEvent::NavigationRefusee(url) => {
                info!("navigation refusee (adresse interne de Chromium) : {url}");
                self.signaler(&format!(
                    "« {} » est interne à Chromium : navigation refusée, la page reste en place.",
                    urls::affichage_court(&url)
                ));
            }
            UserEvent::TunnelBloque { onglet, url } => {
                // Le portier a refuse un site. On ne laisse PAS l'onglet noir : il part sur la
                // page qui explique, laquelle porte l'adresse visee et sait reprendre toute seule
                // des que le tunnel est la (ou que le portier est eteint).
                info!("navigation refusee (tunnel absent) : {url}");
                self.signaler("Tunnel absent : navigation bloquée (Réglages → Réseau).");
                self.verifier_tunnel(true);
                if let Some(id) = onglet.filter(|id| self.trouver(*id).is_some()) {
                    let page = self.page_tunnel(&url);
                    self.naviguer_dedans(id, page);
                }
            }
            UserEvent::TelechargementDebut { onglet, telechargement } => self.telechargement_debut(onglet, telechargement),
            UserEvent::TelechargementEtat { id, termine, interrompu, reprenable, raison, recu } => {
                self.telechargement_etat(id, termine, interrompu, reprenable, raison, recu)
            }
            UserEvent::Doublon { id, de } => self.doublon_trouve(id, de),
            UserEvent::Maj(nouveaute) => self.maj(nouveaute),
            UserEvent::Nouveautes(versions) => self.nouveautes_lues(versions),
            UserEvent::Telechargement {
                url,
                chemin,
                reussi,
            } => {
                // « Ajouter à Chrome » sur la fiche du magasin : WebView2 ne sait pas installer
                // depuis une page, il telecharge le `.crx` — et le fichier restait inerte dans
                // « telechargements ». On reprend ce paquet, a la place de l'utilisateur.
                match suite_telechargement(&url, chemin.as_deref().map(Path::new), reussi) {
                    SuiteTelechargement::InstallerPaquet => {
                        if let Some(fichier) = chemin.as_deref() {
                            self.lancer_installation(installation::Demande::PaquetDuMagasin {
                                chemin: PathBuf::from(fichier),
                                url: url.clone(),
                            });
                            return;
                        }
                    }
                    SuiteTelechargement::InstallerIdentifiant(id) => {
                        info!("magasin : telechargement non exploitable ({url}) — on reprend par l'identifiant {id}");
                        self.lancer_installation(installation::Demande::Magasin {
                            id,
                            source: "magasin".into(),
                        });
                        return;
                    }
                    SuiteTelechargement::Ordinaire => {}
                }
                let nom = chemin
                    .as_deref()
                    .map(|c| {
                        std::path::Path::new(c)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| c.to_string())
                    })
                    .unwrap_or_else(|| urls::affichage_court(&url));
                if reussi {
                    self.signaler(&format!("Téléchargé : {nom}"));
                } else {
                    alerte!("telechargement echoue : {url}");
                    self.signaler(&format!("Téléchargement échoué : {nom}"));
                }
            }
        }
    }

    /// Relit l'adresse affichee par la webview d'un onglet (navigation sans rechargement :
    /// `history.pushState`). Rend `true` si elle a change.
    pub(super) fn actualiser_adresse(&mut self, id: TabId) -> bool {
        let Some(url) = self.webviews.get(&id).and_then(|w| w.url().ok()) else { return false };
        let url = retranscrire_interne(&url);
        if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("trame:")) {
            return false;
        }
        match self.onglet_mut(id) {
            Some(o) if o.url != url => {
                o.url = url;
                true
            }
            _ => false,
        }
    }

    pub(super) fn sur_chargement(&mut self, id: TabId, termine: bool, url: String) {
        // wry reecrit `trame://localhost/x` en `http://trame.localhost/x` sous Windows.
        // Sans cette retranscription, la page interne ne serait plus reconnue comme telle
        // (adresse affichee fausse, etat non pousse a la page d'accueil).
        let url = retranscrire_interne(&url);
        // La page vide de naissance d'un onglet (voir `creer_onglet_webview`) ne compte pas : ni
        // comme adresse, ni comme premier chargement.
        if url == "about:blank" {
            return;
        }
        let url_utilisable = url.starts_with("http://")
            || url.starts_with("https://")
            || url.starts_with("trame:");
        if let Some(o) = self.onglet_mut(id) {
            if url_utilisable && !url.is_empty() {
                o.url = url.clone();
            }
            o.chargement = !termine;
        }
        if !termine {
            self.pousser_etat();
            return;
        }
        self.rejoindre_fil_du_site(id);
        if let Some(debut) = self.premier_chargement.remove(&id) {
            info!(
                "onglet {id} : premier chargement termine en {} ms",
                maintenant_ms().saturating_sub(debut)
            );
            if self.actif == Some(id) {
                self.jalon("onglet affiche charge");
            }
        }
        if self.recharger_apres_chargement.remove(&id) {
            info!("onglet {id} recharge (differe a la fin de son chargement)");
            self.recharger_onglet(id);
        }

        // Historique : uniquement du web reel, et jamais depuis une navigation privee.
        if url.starts_with("http") && !self.onglet_prive(id) {
            let titre = self.trouver(id).map(|o| o.libelle()).unwrap_or_default();
            let deja = self
                .historique
                .last()
                .map(|e| e.url == url && maintenant_ms().saturating_sub(e.ts) < 3_000)
                .unwrap_or(false);
            if !deja {
                let entree = EntreeHistorique {
                    url: url.clone(),
                    titre,
                    ts: maintenant_ms(),
                };
                self.profil.ajouter_historique(&entree);
                self.historique.push(entree);
                if self.historique.len() > 5000 {
                    self.historique.remove(0);
                }
            }
        }

        // Extensions : injection en fin de chargement.
        let a_injecter: Vec<String> = extensions::applicables(&self.extensions, &url)
            .into_iter()
            .map(extensions::injection)
            .collect();
        for js in a_injecter {
            self.eval_sur(Source::Onglet(id), &js);
        }

        // Regles de masquage (le zappeur), apres les extensions pour passer au-dessus.
        self.appliquer_zap(id);

        // Position de lecture : on remet l'onglet la ou il etait.
        if let Some(y) = self.defilement_a_restaurer.remove(&id) {
            let js = format!("window.scrollTo(0, {});", y.max(0.0));
            self.eval_sur(Source::Onglet(id), &js);
        }

        // Favicon : aucune API WebView2, on interroge le document.
        let proxy = self.proxy.clone();
        if let Some(w) = self.webviews.get(&id) {
            let _ = w.evaluate_script_with_callback(
                r#"(function(){try{var l=document.querySelector('link[rel~="icon"][href]');if(!l)return "";return new URL(l.getAttribute("href"),location.href).href;}catch(e){return "";}})()"#,
                move |valeur| {
                    let url = serde_json::from_str::<String>(&valeur).unwrap_or_default();
                    let _ = proxy.send_event(UserEvent::Icone { onglet: id, url });
                },
            );
        }

        self.marquer_modifie();
        self.pousser_etat();
    }

/// Les configurations de tunnel rangées dans le profil, telles que l'interface les liste.
/// Une seule est active : c'est elle qui se monte au démarrage.
pub(super) fn etat_tunnels(racine: &std::path::Path) -> serde_json::Value {
    let actif = crate::tunnel::actif(racine);
    let liste: Vec<serde_json::Value> = crate::tunnel::lister(racine)
        .iter()
        .map(|e| {
            json!({
                "id": e.id,
                "nom": e.nom,
                "resume": e.resume(),
                "endpoint": e.endpoint,
                "actif": actif.as_deref() == Some(e.id.as_str()),
            })
        })
        .collect();
    json!({ "actif": actif, "liste": liste })
}
}
