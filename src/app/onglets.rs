//! Onglets et fils : ouvrir, tisser, activer, réveiller, endormir, fermer.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- onglets

    pub fn ouvrir_onglet(
        &mut self,
        url: String,
        declencheur: Declencheur,
        parent: Option<TabId>,
    ) -> TabId {
        self.ouvrir_onglet_dans(url, declencheur, parent, None)
    }

    /// Ouvre un onglet en imposant son fil, sans passer par le tissage.
    ///
    /// C'est ce qu'il faut pour la navigation privee : la webview est creee **dans** cette
    /// fonction, donc deplacer l'onglet apres coup le laisserait dans le profil principal — le
    /// fil prive n'aurait alors qu'un nom (defaut constate le 2026-11-23 par le banc, qui ne
    /// voyait aucun profil `prive-*` sur le disque).
    pub fn ouvrir_onglet_dans(
        &mut self,
        url: String,
        declencheur: Declencheur,
        parent: Option<TabId>,
        fil_impose: Option<ThreadId>,
    ) -> TabId {
        self.ouvrir_onglet_mode(url, declencheur, parent, fil_impose, true)
    }

    /// Comme `ouvrir_onglet_dans`, mais `premier_plan = false` ouvre l'onglet **en arrière-plan** :
    /// il se crée, se charge, mais ne prend pas la place de l'onglet affiché. C'est ce qu'il faut
    /// pour un lien reçu de Windows quand une vidéo est en plein écran : prendre l'écran la faisait
    /// sortir du plein écran (constat de Clément, 2026-11-27).
    pub fn ouvrir_onglet_mode(
        &mut self,
        url: String,
        declencheur: Declencheur,
        parent: Option<TabId>,
        fil_impose: Option<ThreadId>,
        premier_plan: bool,
    ) -> TabId {
        let url = self.adresse_propre(url);
        // Portier « tunnel obligatoire » : un site ne s'ouvre pas sans tunnel. On montre la page
        // qui explique, plutot que d'ouvrir un onglet sur une adresse qui ne chargera jamais.
        let url = if self.tunnel_bloque(&url) {
            info!("portier tunnel : {url} remplace par la page du tunnel");
            self.page_tunnel(&url)
        } else {
            url
        };
        // Une adresse interne de Chromium ne mene nulle part ici : WebView2 la refuse et la
        // webview reste bloquee sur « ERR_INVALID_URL ». Mieux vaut un onglet neuf et une
        // explication qu'une page morte dont on ne sait pas sortir.
        let url = if urls::interne_chromium(&url) {
            info!("adresse interne refusee : {url}");
            self.signaler(&format!(
                "« {} » est une adresse interne de Chromium : Trame ne peut pas la servir.",
                urls::affichage_court(&url)
            ));
            urls::NOUVEL_ONGLET.to_string()
        } else {
            url
        };
        let now = maintenant_ms();
        let id = self.prochain_id_onglet();
        let mut onglet = Onglet::neuf(id, url, 0, declencheur, now);
        onglet.parent = parent;

        // Tissage : on cherche un fil d'accueil.
        let candidat = weave::evaluer(&onglet, &self.session.onglets, &self.session.fils, now);
        let fil_du_site = if onglet.interne() {
            None
        } else {
            weave::fil_du_site(&onglet.domaine(), &self.session.onglets, &self.session.fils, None)
        };
        let fil = match fil_impose {
            Some(f) => f,
            None => match candidat {
                Some((fil, score)) if score >= weave::SEUIL_TISSAGE => fil,
                // Pas de fil d'accueil par le tissage, mais un groupe de ce seul site existe :
                // l'onglet le rejoint plutôt que d'ouvrir un groupe de plus.
                _ if fil_du_site.is_some() => fil_du_site.unwrap_or_default(),
                _ => {
                    let nom = weave::nommer(&[], &self.session.onglets);
                    let id_fil = self.prochain_id_fil();
                    let nom = if nom.trim().is_empty() || nom == "Fil" {
                        format!("Fil {id_fil}")
                    } else {
                        nom
                    };
                    self.session.fils.push(Fil::neuf(id_fil, nom, now));
                    id_fil
                }
            },
        };
        onglet.fil = fil;
        if let Some(f) = self.fil_mut(fil) {
            f.actif_le = now;
        }
        self.session.onglets.push(onglet);
        self.renommer_fils_auto();
        if premier_plan {
            self.actif = Some(id);
            self.vue_trame = false;
            if let Some(v) = &self.vue {
                let _ = v.set_visible(false);
            }
        }
        self.reveiller(id);
        if premier_plan {
            // Un onglet ouvert depuis la Couture doit MASQUER les autres : sans cela, l'ancienne
            // page reste visible sous la nouvelle, et l'onglet actif semble ne pas s'ouvrir.
            let montrer = !self.vue_trame;
            self.montrer_seul(id, montrer);
            if let Some(w) = self.webviews.get(&id) {
                let _ = w.focus();
            }
        }
        self.marquer_modifie();
        self.pousser_etat();
        id
    }

    /// L'adresse telle que Trame doit la demander : sans ses parametres de pistage si le
    /// reglage est actif. A appliquer **avant** toute navigation lancee par Trame : la garde de
    /// navigation arrive trop tard pour elles — mesure du 2026-11-22, l'adresse sale atteignait
    /// le serveur avant d'etre refusee (scenario `w`).
    pub(super) fn adresse_propre(&self, url: String) -> String {
        if !self.reglages.nettoyer_adresses {
            return url;
        }
        match urls::nettoyer(&url, self.reglages.garder_affiliation) {
            Some(propre) => {
                info!("adresse nettoyee a la source ({} caracteres de pistage retires)", url.len().saturating_sub(propre.len()));
                propre
            }
            None => url,
        }
    }

    pub(super) fn naviguer_actif(&mut self, saisie: &str) {
        let url = urls::normaliser_avec(saisie, &self.reglages.moteur);
        let url = self.adresse_propre(url);
        self.aide_sur_saisie(&url);
        let Some(id) = self.actif else {
            self.ouvrir_onglet(url, Declencheur::Saisie, None);
            return;
        };
        self.naviguer_dedans(id, url);
    }

    /// Ouvre `url` **dans** l'onglet `id` (sans onglet de plus). Utilisé par la barre d'adresse, et
    /// par une fenêtre demandée par une page : Trame refuse la fenêtre, la page s'ouvre donc dans
    /// l'onglet d'où vient la demande plutôt que dans un onglet de plus.
    pub(super) fn naviguer_dedans(&mut self, id: TabId, url: String) {
        if self.trouver(id).is_none() {
            return;
        }
        // Navigation DEMANDEE pour cet onglet (barre d'adresse, Couture, commande) : meme s'il est
        // epingle, elle se fait ici — l'epingle ne renvoie vers un nouvel onglet que les liens
        // suivis DANS la page (garde de navigation, `sites_epingles`).
        if url.starts_with("http") {
            if let Ok(mut voulues) = self.navigations_voulues.lock() {
                voulues.insert(id);
            }
        }
        // Portier « tunnel obligatoire » : meme regle que pour un onglet neuf.
        let url = if self.tunnel_bloque(&url) {
            info!("portier tunnel : {url} remplace par la page du tunnel");
            self.page_tunnel(&url)
        } else {
            url
        };
        if let Some(o) = self.onglet_mut(id) {
            o.url = url.clone();
            o.titre = urls::nom_page_interne(&url).unwrap_or("").to_string();
            o.chargement = true;
            o.defilement = 0.0;
        }
        if !self.webviews.contains_key(&id) {
            // L'onglet dort : le réveil charge l'adresse qu'on vient d'écrire dans la session.
            self.reveiller(id);
        } else {
            if let Some(w) = self.webviews.get(&id) {
                if let Err(e) = charger(w, &url) {
                    alerte!("navigation vers {url} impossible : {e}");
                }
                let _ = w.set_visible(!self.vue_trame);
            }
        }
        self.defilement_a_restaurer.remove(&id);
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Montre l'onglet `id` (si `montrer`) et escamote les autres, au plus vite.
    ///
    /// Mesure du 2026-11-23 (vrai binaire) : CACHER la page quittee coute 26 a 35 ms dans le
    /// moteur (`put_IsVisible(false)`), et changer d'onglet attendait ce delai avant que rien ne
    /// change a l'ecran. Desormais la page quittee est d'abord reduite a une taille nulle — ce
    /// qui la fait disparaitre sans attendre — et cachee pour de bon a l'evenement suivant, une
    /// fois la nouvelle page affichee et l'etat pousse.
    pub(super) fn montrer_seul(&mut self, id: TabId, montrer: bool) {
        // Cote a cote : deux pages restent visibles, appliquer_geometrie les place ensuite ;
        // l'escamotage differe cacherait la seconde.
        if self.session.cote.is_some() {
            for (tid, w) in self.webviews.iter() {
                crate::moteur_ext::regler_visible(w, *tid == id && montrer);
            }
            return;
        }
        // Hors de l'ecran, a sa taille : une page reduite a 0 x 0 ne recoit plus le changement de
        // visibilite (elle restait « visible » pour Chromium une fois cachee — constate le
        // 2026-11-23 par document.visibilityState).
        let geo = self.geometrie_courante();
        let ailleurs = wry::Rect {
            position: tao::dpi::PhysicalPosition::new(-32_000, -32_000).into(),
            size: geo.contenu.size,
        };
        let mut a_cacher = Vec::new();
        for (tid, w) in self.webviews.iter() {
            if *tid == id {
                crate::moteur_ext::regler_visible(w, montrer);
            } else if crate::moteur_ext::est_visible(w) {
                let _ = w.set_bounds(ailleurs);
                a_cacher.push(*tid);
            }
        }
        if !a_cacher.is_empty() {
            let _ = self.proxy.send_event(UserEvent::CacherDiffere(a_cacher));
        }
    }

    /// Seconde moitie de `montrer_seul` : cache pour de bon les pages escamotees et leur rend
    /// leur place (cachee), sauf celles qui sont redevenues l'onglet affiche entre-temps.
    pub(super) fn cacher_differe(&mut self, ids: Vec<TabId>) {
        let geo = self.geometrie_courante();
        for id in ids {
            if Some(id) == self.actif && !self.vue_trame {
                if let Some(w) = self.webviews.get(&id) {
                    let _ = w.set_bounds(geo.contenu);
                }
                continue;
            }
            if let Some(w) = self.webviews.get(&id) {
                crate::moteur_ext::regler_visible(w, false);
                let _ = w.set_bounds(geo.contenu);
            }
        }
        if self.session.cote.is_some() {
            self.appliquer_geometrie();
        }
    }
    pub(super) fn activer(&mut self, id: TabId) {
        if self.trouver(id).is_none() {
            return;
        }
        // Quitter le plein écran AVANT de changer d'onglet : une page passée en arrière-plan n'a
        // plus le droit de sortir du plein écran elle-même (son document n'est plus actif, mesure
        // du 2026-11-27 : `exitFullscreen` restait sans effet), et les deux états divergeaient —
        // vidéo « beuguée » et fenêtre qui saute. On lui laisse donc la sortie, puis on change.
        if self.plein_ecran.is_some() && self.plein_ecran != Some(id) {
            self.quitter_plein_ecran();
        }
        // Activer l'onglet en mini-fenetre le ramene dans la fenetre principale.
        if self.onglet_flottant() == Some(id) {
            self.ramener_flottant();
        }
        // Changer d'onglet referme le coup d'oeil : il appartient a la page qu'on quitte.
        if self.actif != Some(id) {
            self.fermer_apercu();
        }
        if self.actif != Some(id) {
            // Temps passe sur l'onglet precedent.
            let now = maintenant_ms();
            if let Some(ancien) = self.actif {
                if let Some(o) = self.onglet_mut(ancien) {
                    o.temps_actif_ms = o
                        .temps_actif_ms
                        .saturating_add(now.saturating_sub(o.dernier_focus));
                    o.dernier_focus = now;
                }
            }
        }
        let ancien_actif = self.actif;
        self.actif = Some(id);
        if ancien_actif != Some(id) {
            self.aide_sur_activation(ancien_actif, id);
        }
        let now = maintenant_ms();
        if let Some(o) = self.onglet_mut(id) {
            vitality::sur_focus(o, now);
        }
        let fil = self.trouver(id).map(|o| o.fil);
        if let Some(fil) = fil {
            if let Some(f) = self.fil_mut(fil) {
                f.actif_le = now;
            }
        }
        self.vue_trame = false;
        if let Some(v) = &self.vue {
            let _ = v.set_visible(false);
        }
        if self.panneau_ouvert {
            self.panneau_ouvert = false;
            self.appliquer_geometrie();
        }
        if let Some(o) = self.onglet_mut(id) {
            o.rendez_vous = None;
            o.revenu = false;
        }
        if !self.webviews.contains_key(&id) {
            // Le reveil bloque la boucle ~100 ms (le moteur recree la page) : le rail montre
            // d'abord l'onglet choisi, la page suit.
            self.envoyer_etat();
            self.reveiller(id);
        }
        self.montrer_seul(id, true);
        if self.session.cote.is_some() {
            self.preparer_cote();
            self.appliquer_geometrie();
        }
        // L'onglet montre repasse en memoire normale tout de suite, pas au battement suivant.
        self.ajuster_memoire(maintenant_ms());
        if let Some(w) = self.webviews.get(&id) {
            let _ = w.focus();
        }
        if let Some(o) = self.trouver(id) {
            let titre = o.libelle();
            self.window.set_title(&format!("{titre} — Trame"));
        }
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Liens recus de l'exterieur (Trame navigateur par defaut) : chacun s'ouvre dans un onglet,
    /// et la fenetre revient au premier plan. Une demande vide = simplement revenir devant.
    pub(super) fn relever_liens_externes(&mut self) {
        let demandes = crate::externe::relever(self.profil.racine());
        if demandes.is_empty() {
            return;
        }
        for adresse in demandes {
            if adresse.is_empty() {
                info!("lien externe : retour au premier plan");
                continue;
            }
            info!("lien externe : {}", urls::affichage_court(&adresse));
            // Une vidéo en plein écran : le lien s'ouvre EN ARRIÈRE-PLAN. Le prendre au premier
            // plan faisait sortir la vidéo du plein écran, et l'écran restait en affichage plein
            // écran dans une fenêtre normale (constat de Clément, 2026-11-27).
            let premier_plan = self.plein_ecran.is_none();
            let id = self.ouvrir_onglet_mode(adresse, Declencheur::NouvelOnglet, None, None, premier_plan);
            if premier_plan {
                self.activer(id);
            } else {
                info!("lien externe : ouvert en arrière-plan (plein écran en cours)");
            }
        }
        self.window.set_minimized(false);
        self.window.set_focus();
        self.pousser_etat();
    }

    /// Verifie en arriere-plan si Trame est le navigateur par defaut (lecture du registre).
    pub(super) fn verifier_par_defaut(&self) {
        // Une lecture toutes les 5 s au plus : `refocaliser` l'appelle a chaque retour du focus,
        // et une rafale de retours (fenetre qui clignote) ne doit pas lancer une rafale de `reg`.
        static DERNIERE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let maintenant = maintenant_ms();
        let avant = DERNIERE.load(std::sync::atomic::Ordering::Relaxed);
        if maintenant.saturating_sub(avant) < 5_000 {
            return;
        }
        DERNIERE.store(maintenant, std::sync::atomic::Ordering::Relaxed);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let oui = crate::externe::est_par_defaut();
            let _ = proxy.send_event(UserEvent::ParDefaut(oui));
        });
    }

    /// Filet de securite : un onglet rouvert, affiche, dont le premier chargement n'a toujours
    /// pas abouti apres `SECOURS_CHARGEMENT_MS` est recharge **une fois**.
    ///
    /// Constate le 2026-11-21 sur le profil reel : l'onglet Amazon, recree a la fermeture d'un
    /// voisin, est reste noir — aucun chargement n'a abouti (rien a l'historique) jusqu'a ce que
    /// l'utilisateur recharge a la main. La cause n'est pas reproduite ; ce filet fait ce qu'il a
    /// fait, et le journal dira la prochaine fois si le chargement avait commence.
    pub(super) fn secours_chargement(&mut self, now: u64) {
        let Some(actif) = self.actif else { return };
        if self.vue_trame || self.secours_faits.contains(&actif) {
            return;
        }
        let Some(debut) = self.premier_chargement.get(&actif).copied() else { return };
        // Une page lente qui charge n'est pas une page bloquee : on lui laisse 30 s ; une page
        // dont le chargement n'a meme pas commence, 12 s.
        let commence = self.trouver(actif).map(|o| o.chargement).unwrap_or(false);
        let delai = if commence { SECOURS_CHARGEMENT_LENT_MS } else { SECOURS_CHARGEMENT_MS };
        if now.saturating_sub(debut) < delai {
            return;
        }
        let web = self
            .trouver(actif)
            .map(|o| o.url.starts_with("http://") || o.url.starts_with("https://"))
            .unwrap_or(false);
        if !web {
            return;
        }
        alerte!(
            "onglet {actif} : premier chargement sans fin apres {} s ({}) — rechargement de secours",
            delai / 1000,
            if commence { "commence, jamais termine" } else { "jamais commence" }
        );
        self.secours_faits.insert(actif);
        self.premier_chargement.insert(actif, now);
        if let Some(w) = self.webviews.get(&actif) {
            // Releve AVANT le rechargement : ce qui coince, par site, et le service worker.
            // Pourquoi : juste apres la mise a jour 0.4.110 (2026-12-04), Gmail est reste a
            // moitie charge sur les deux PC de Clement (icones, logo, theme absents), F5 n'y
            // faisait rien, une relance de Trame reparait. Le banc `eprouver-relance-maj.mjs`
            // ne le reproduit pas : ce releve dira la prochaine fois ce qui bloquait. Aucune
            // reponse = page figee (le moteur n'execute plus rien), ce qui est deja une reponse.
            let proxy = self.proxy.clone();
            let _ = w.evaluate_script_with_callback(RELEVE_BLOCAGE, move |v| {
                // Le moteur rend la valeur encodee en JSON : une chaine dans une chaine.
                let v = serde_json::from_str::<String>(&v).unwrap_or(v);
                let _ = proxy.send_event(UserEvent::Log(format!("onglet {actif} : releve du chargement bloque : {v}")));
            });
            let _ = w.set_visible(true);
            let _ = w.reload();
        }
    }

    /// Coup d'oeil : ouvre `url` dans un apercu flottant, par-dessus la page, dans le profil du
    /// fil affiche (cloison comprise). Un second coup d'oeil remplace le premier.
    pub(super) fn ouvrir_apercu(&mut self, url: &str) {
        let palette_apercu = self.palette();
        let url = urls::nettoyer(url, self.reglages.garder_affiliation)
            .filter(|_| self.reglages.nettoyer_adresses)
            .unwrap_or_else(|| url.to_string());
        if let Some(w) = &self.apercu {
            let _ = charger(w, &url);
            self.apercu_url = url;
            return;
        }
        let fil = self.actif.and_then(|a| self.trouver(a)).map(|o| o.fil);
        let cloison = fil.and_then(|f| self.cloison_du_fil(f));
        let geo = self.geometrie_courante();
        let proxy = self.proxy.clone();
        let p_charge = self.proxy.clone();
        let p_fenetre = self.proxy.clone();
        let garde = self.garde_navigation(None);
        let mut contexte = verrou_contexte();
        let builder = self.habiller(WebViewBuilder::new_with_web_context(&mut contexte));
        let builder = match &cloison {
            Some(c) => {
                use wry::WebViewBuilderExtWindows;
                builder.with_profile_name(c.profil.clone())
            }
            None => builder,
        };
        let resultat = builder
            .with_url(&url)
            .with_bounds(geo.contenu)
            .with_visible(true)
            .with_focused(true)
            // L'apercu montre un vrai site : meme canevas blanc que l'onglet (voir `TOILE`).
            .with_background_color(TOILE)
            .with_navigation_handler(garde)
            .with_initialization_script(crate::teinte::injecter(APERCU, &palette_apercu))
            .with_on_page_load_handler(move |_, url| {
                let _ = p_charge.send_event(UserEvent::ApercuAdresse(url));
            })
            .with_new_window_req_handler(move |url, f| {
                if fenetre_extension(&url, f.size.is_some()) || fenetre_de_page(&url, f.size.is_some()) {
                    return NewWindowResponse::Allow;
                }
                let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre { onglet: 0, url });
                NewWindowResponse::Deny
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::Ipc {
                    source: Source::Apercu,
                    corps: req.body().clone(),
                    origine: req.uri().to_string(),
                });
            })
            .build_as_child(&self.window);
        drop(contexte);
        match resultat {
            Ok(w) => {
                info!("coup d'oeil : {}", urls::affichage_court(&url));
                let _ = crate::moteur_ext::intercepter_pistage(
                    &w,
                    self.nettoyage.clone(),
                    self.blocage.avec_filtres(extensions::filtres_bloquer(&self.extensions)),
                    self.proxy.clone(),
                    0,
                );
                self.apercu = Some(w);
                self.apercu_url = url;
                if self.panneau_ouvert {
                    self.panneau_ouvert = false;
                }
                self.appliquer_geometrie();
                self.pousser_etat();
            }
            Err(e) => alerte!("coup d'oeil impossible ({e})"),
        }
    }

    pub(super) fn fermer_apercu(&mut self) {
        if self.apercu.take().is_some() {
            info!("coup d'oeil ferme");
            self.apercu_url.clear();
            if let Some(o) = &self.ombre_apercu {
                o.cacher();
            }
            if let Some(id) = self.actif {
                if let Some(w) = self.webviews.get(&id) {
                    let _ = w.focus();
                }
            }
            self.pousser_etat();
        }
    }

    /// Le palier entre « ouvert » et « en veille » : un onglet reveille mais cache depuis
    /// `MEMOIRE_BASSE_APRES_MS` passe en memoire basse (WebView2 rend caches et tas) ; il garde
    /// sa page, sa position, ses scripts. L'onglet visible est toujours en niveau normal. Fenetre
    /// reduite : tous les onglets sont caches, donc tous y passent apres le meme delai.
    pub(super) fn ajuster_memoire(&mut self, now: u64) {
        let actif_ok = self.reglages.memoire_basse;
        let reduite = self.window.is_minimized();
        let ids: Vec<TabId> = self.webviews.keys().copied().collect();
        for id in ids {
            let visible = self.incrustes.contains(&id)
                || (!reduite && !self.vue_trame && (Some(id) == self.actif || self.dans_cote_affiche(id)));
            // L'instant ou l'onglet a ete cache est note dans tous les cas : la pause s'en sert
            // aussi, meme quand la memoire basse est coupee.
            let cache_depuis = if visible {
                now
            } else {
                *self.cache_depuis.entry(id).or_insert(now)
            };
            let voulu_bas = actif_ok && !visible && now.saturating_sub(cache_depuis) >= MEMOIRE_BASSE_APRES_MS;
            if visible {
                self.cache_depuis.remove(&id);
            }
            let est_bas = self.en_memoire_basse.contains(&id);
            if voulu_bas == est_bas {
                continue;
            }
            let Some(w) = self.webviews.get(&id) else { continue };
            match crate::moteur_ext::niveau_memoire(w, voulu_bas) {
                Ok(()) => {
                    if voulu_bas {
                        self.en_memoire_basse.insert(id);
                        info!("onglet {id} : memoire basse (cache depuis {} s)", MEMOIRE_BASSE_APRES_MS / 1000);
                    } else {
                        self.en_memoire_basse.remove(&id);
                        info!("onglet {id} : memoire normale");
                    }
                }
                Err(e) => {
                    alerte!("onglet {id} : niveau de memoire refuse ({e})");
                    // On ne reessaie pas a chaque battement : on le note comme fait.
                    if voulu_bas {
                        self.en_memoire_basse.insert(id);
                    } else {
                        self.en_memoire_basse.remove(&id);
                    }
                }
            }
        }
        // Pause : un onglet cache depuis longtemps arrete ses scripts et ses minuteries (CPU ~ 0),
        // sauf s'il joue du son, s'il charge, ou si c'est une page interne de Trame. L'onglet
        // affiche est repris avant tout.
        let ids: Vec<TabId> = self.webviews.keys().copied().collect();
        for id in ids {
            let visible = self.incrustes.contains(&id)
                || (!reduite && !self.vue_trame && (Some(id) == self.actif || self.dans_cote_affiche(id)));
            if visible {
                if self.en_pause.remove(&id) | self.pause_demandee.remove(&id) {
                    if let Some(w) = self.webviews.get(&id) {
                        crate::moteur_ext::reprendre(w);
                    }
                    info!("onglet {id} : repris");
                }
                continue;
            }
            if !self.reglages.pause_onglets || self.pause_demandee.contains(&id) {
                continue;
            }
            let cache = now.saturating_sub(self.cache_depuis.get(&id).copied().unwrap_or(now));
            if cache < pause_apres_ms() {
                continue;
            }
            let Some(o) = self.trouver(id) else { continue };
            if o.chargement || o.interne() || o.epingle {
                continue;
            }
            let Some(w) = self.webviews.get(&id) else { continue };
            if crate::moteur_ext::joue_du_son(w) {
                continue;
            }
            self.pause_demandee.insert(id);
            crate::moteur_ext::suspendre(w, self.proxy.clone(), id);
        }

        // Onglets endormis ou fermes : leur webview n'existe plus, on oublie leur etat.
        let vivantes = &self.webviews;
        self.cache_depuis.retain(|id, _| vivantes.contains_key(id));
        self.en_memoire_basse.retain(|id| vivantes.contains_key(id));
        self.en_pause.retain(|id| vivantes.contains_key(id));
        self.pause_demandee.retain(|id| vivantes.contains_key(id));
        self.incrustes.retain(|id| vivantes.contains_key(id));
    }

    pub(super) fn reveiller(&mut self, id: TabId) {
        // L'onglet en mini-fenetre est eveille, ailleurs : ne pas lui creer une seconde page.
        if self.webviews.contains_key(&id) || self.onglet_flottant() == Some(id) {
            return;
        }
        if let Some(defilement) = self.trouver(id).map(|o| o.defilement) {
            if defilement > 1.0 {
                self.defilement_a_restaurer.insert(id, defilement);
            }
        }
        // Avant la creation : l'alignement d'une cloison, lance pendant la creation, peut
        // demander un rechargement — il doit savoir que la premiere navigation n'a pas abouti.
        self.premier_chargement.insert(id, maintenant_ms());
        self.secours_faits.remove(&id);
        if let Some(w) = self.creer_onglet_webview(id) {
            // wry cree chaque webview au premier plan : un onglet reveille pendant que le menu
            // est ouvert passerait par-dessus. On retablit l'ordre.
            crate::fenetres::clip_soeurs(&w);
            self.webviews.insert(id, w);
            let geo = self.geometrie_courante();
            self.superposer(&geo);
            // L'onglet est en place : maintenant seulement, sa page (voir `creer_onglet_webview`).
            // Elle REMPLACE la page blanche de la création : sinon le bouton Retour serait actif
            // dès l'ouverture, et ramènerait sur `about:blank` (constat du 2026-11-26).
            if let Some(url) = self.navigation_differee.remove(&id) {
                // Portier « tunnel obligatoire » : un onglet RÉVEILLÉ ne charge pas un site sans
                // tunnel. Sans ce contrôle, la navigation partait se faire refuser par la garde et
                // l'onglet restait noir (constat de Clément, 2026-11-27 : `app.clem-informatique.com`
                // réveillé, page vide).
                let url = if self.tunnel_bloque(&url) {
                    info!("portier tunnel : onglet {id} reveille, page du tunnel a la place de {url}");
                    self.page_tunnel(&url)
                } else {
                    url
                };
                if let Some(w) = self.webviews.get(&id) {
                    if let Err(e) = remplacer_entree(w, &url) {
                        // Document pas encore prêt : on retombe sur un chargement ordinaire, et
                        // l'entrée blanche reste — c'est l'état d'avant, pas une régression.
                        info!("onglet {id} : remplacement de l'entrée blanche impossible ({e})");
                        if let Err(e) = charger(w, &url) {
                            alerte!("onglet {id} : chargement de {url} impossible ({e})");
                        }
                    }
                }
            }
            if let Some(o) = self.onglet_mut(id) {
                o.eveille = true;
            }
            info!("onglet {id} reveille");
        }
    }

    pub(super) fn endormir(&mut self, id: TabId) -> bool {
        if self.actif == Some(id) || self.dans_cote_affiche(id) || self.incrustes.contains(&id) {
            return false;
        }
        let retire = self.webviews.remove(&id).is_some();
        if retire {
            if let Some(o) = self.onglet_mut(id) {
                o.eveille = false;
                o.chargement = false;
            }
            info!("onglet {id} endormi (webview detruite)");
        }
        retire
    }

    pub(super) fn fermer_onglet(&mut self, id: TabId) {
        // Fermer l'onglet ferme aussi sa mini-fenetre (page puis fenetre).
        if self.onglet_flottant() == Some(id) {
            self.flottant = None;
        }
        if matches!(self.session.cote, Some((g, d)) if g == id || d == id) {
            self.session.cote = None;
        }
        let Some(position) = self.session.onglets.iter().position(|o| o.id == id) else {
            return;
        };
        // Voisins calcules AVANT la suppression. On prend le voisin le plus proche, et on
        // privilegie le meme fil : sauter au PREMIER onglet du fil faisait atterrir sur une
        // page sans rapport (constate a l'usage).
        // Un onglet en rendez-vous n'est pas un voisin : il doit rester de cote jusqu'a son heure.
        let present = |o: &&Onglet| o.rendez_vous.is_none();
        let suivant_fil = self.session.onglets[position + 1..]
            .iter()
            .filter(present)
            .find(|o| o.fil == self.session.onglets[position].fil)
            .map(|o| o.id);
        let precedent_fil = self.session.onglets[..position]
            .iter()
            .rev()
            .filter(present)
            .find(|o| o.fil == self.session.onglets[position].fil)
            .map(|o| o.id);
        let precedent = self.session.onglets[..position].iter().rev().find(present).map(|o| o.id);
        let suivant = self.session.onglets[position + 1..].iter().find(present).map(|o| o.id);

        let onglet = self.session.onglets.remove(position);
        self.webviews.remove(&id);
        // On garde de quoi rouvrir (Ctrl+Maj+T), sans limite raisonnable.
        self.aide_sur_fermeture(&onglet.url);
        self.fermes.push(onglet.clone());
        if self.fermes.len() > 25 {
            self.fermes.remove(0);
        }
        if self.session.onglets.is_empty() {
            let now = maintenant_ms();
            let fil = self.prochain_id_fil();
            self.session.fils.push(Fil::neuf(fil, "Depart".to_string(), now));
            let mut o = Onglet::neuf(
                self.prochain_id_onglet(),
                urls::NOUVEL_ONGLET.to_string(),
                fil,
                Declencheur::NouvelOnglet,
                now,
            );
            o.titre = "Nouvel onglet".to_string();
            let nouvel = o.id;
            self.session.onglets.push(o);
            self.actif = Some(nouvel);
            self.reveiller(nouvel);
        } else if self.actif == Some(id) {
            // Ordre de choix : l'onglet d'ou il a ete ouvert s'il est encore la et du meme fil
            // (fermer la page ouverte depuis une video ramene a la video), puis le voisin suivant
            // du meme fil, le precedent du meme fil, le precedent dans la liste, le suivant, le
            // premier onglet.
            let origine = onglet.parent.filter(|p| {
                self.trouver(*p)
                    .map(|o| o.fil == onglet.fil && o.rendez_vous.is_none())
                    .unwrap_or(false)
            });
            let voisin = origine
                .or(suivant_fil)
                .or(precedent_fil)
                .or(precedent)
                .or(suivant)
                .or_else(|| self.session.onglets.iter().find(present).map(|o| o.id))
                .or_else(|| self.session.onglets.first().map(|o| o.id));
            if let Some(v) = voisin {
                if let Some(o) = self.trouver(v) {
                    info!("fermeture de l'onglet {id} : on active {} ({})", v, o.libelle());
                }
                self.actif = None;
                self.activer(v);
            }
        }
        self.nettoyer_fils();
        self.renommer_fils_auto();
        self.marquer_modifie();
        self.pousser_etat();
    }

    pub(super) fn rouvrir_ferme(&mut self) {
        if let Some(mut onglet) = self.fermes.pop() {
            let id = self.prochain_id_onglet();
            onglet.id = id;
            onglet.declencheur = Declencheur::Reouverture;
            onglet.eveille = false;
            onglet.chargement = false;
            if !self.session.fils.iter().any(|f| f.id == onglet.fil) {
                let fil = self.prochain_id_fil();
                self.session.fils.push(Fil::neuf(fil, "Reouverture".to_string(), maintenant_ms()));
                onglet.fil = fil;
            }
            self.session.onglets.push(onglet);
            self.actif = Some(id);
            self.reveiller(id);
            self.marquer_modifie();
            self.pousser_etat();
        }
    }

    pub(super) fn nettoyer_fils(&mut self) {
        let utilises: Vec<ThreadId> = self.session.onglets.iter().map(|o| o.fil).collect();
        // Un fil prive qui disparait emporte son profil WebView2 : c'est la seule facon d'etre
        // sur que rien de la session privee ne reste sur le disque.
        let prives_perdus: Vec<ThreadId> = self
            .session
            .fils
            .iter()
            .filter(|f| f.prive && !utilises.contains(&f.id))
            .map(|f| f.id)
            .collect();
        self.session.fils.retain(|f| utilises.contains(&f.id));
        if !prives_perdus.is_empty() {
            // Les webviews de ces fils sont deja detruites (on ne ferme un fil qu'une fois ses
            // onglets fermes) : le dossier n'est plus tenu par le moteur.
            for _ in prives_perdus {
                self.purger_prives();
            }
            info!("navigation privee : fil ferme, profil efface");
        }
    }

    pub(super) fn renommer_fils_auto(&mut self) {
        let mut mises: Vec<(ThreadId, String)> = Vec::new();
        {
            let onglets = &self.session.onglets;
            for f in self.session.fils.iter() {
                if !f.auto_nom {
                    continue;
                }
                let membres: Vec<&Onglet> = onglets.iter().filter(|o| o.fil == f.id).collect();
                if membres.is_empty() {
                    continue;
                }
                let nom = weave::nommer(&membres, onglets);
                if !nom.trim().is_empty() && nom != f.nom {
                    mises.push((f.id, nom));
                }
            }
        }
        for (id, nom) in mises {
            if let Some(f) = self.fil_mut(id) {
                f.nom = nom;
            }
        }
    }

    pub(super) fn deplacer_vers_fil(&mut self, onglet: TabId, fil: ThreadId) {
        if self.onglet_mut(onglet).is_none() {
            return;
        }
        // Fil 0 = la zone « Deposer ici pour ouvrir un nouveau fil » : on le cree ici.
        // Sans ce cas, le depot etait ignore (aucun fil ne porte l'id 0).
        let fil = if fil == 0 {
            let id_fil = self.prochain_id_fil();
            // Le fil né d'un dépôt est une DÉCISION : il prend le nom du site de l'onglet et le
            // garde (`auto_nom` faux), donc son en-tête. Automatique, ce fil d'un seul onglet
            // s'affichait comme une simple ligne, en bas du rail : « Déposer ici… ne fonctionne
            // pas » (Clément, 2026-12-12) — le dépôt marchait, il ne se voyait pas.
            let nom = self
                .trouver(onglet)
                .map(|o| weave::nommer(&[o], &self.session.onglets))
                .filter(|n| !n.trim().is_empty() && n != "Fil")
                .unwrap_or_else(|| "Nouveau fil".to_string());
            let mut f = Fil::neuf(id_fil, nom, maintenant_ms());
            f.auto_nom = false;
            self.session.fils.push(f);
            id_fil
        } else {
            fil
        };
        if !self.session.fils.iter().any(|f| f.id == fil) {
            return;
        }
        if let Some(o) = self.onglet_mut(onglet) {
            o.fil = fil;
        }
        self.nettoyer_fils();
        self.renommer_fils_auto();
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Un onglet seul dans son groupe automatique (ouvert vide, puis mené sur GitHub) rejoint le
    /// groupe de ce seul site s'il en existe un. Jamais depuis un groupe renommé à la main, privé
    /// ou cloisonné : ceux-là sont des décisions.
    pub(super) fn rejoindre_fil_du_site(&mut self, id: TabId) {
        let Some(o) = self.trouver(id) else { return };
        if o.interne() {
            return;
        }
        let (fil, domaine) = (o.fil, o.domaine());
        let seul = self.session.onglets.iter().filter(|x| x.fil == fil).count() == 1;
        let libre = self
            .session
            .fils
            .iter()
            .find(|f| f.id == fil)
            .map(|f| f.auto_nom && !f.prive && f.cloison.is_none())
            .unwrap_or(false);
        if !seul || !libre {
            return;
        }
        let Some(cible) = weave::fil_du_site(&domaine, &self.session.onglets, &self.session.fils, Some(fil)) else {
            return;
        };
        info!("onglet {id} : rejoint le groupe de {domaine}");
        if let Some(o) = self.onglet_mut(id) {
            o.fil = cible;
        }
        if let Some(f) = self.fil_mut(cible) {
            f.actif_le = maintenant_ms();
        }
        self.nettoyer_fils();
        self.renommer_fils_auto();
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// « Ranger par site » : chaque liste de fils d'un même site devient un seul fil (le premier).
    /// Chaque liste est revérifiée ici : l'aperçu du rail a pu vieillir entre-temps.
    pub(super) fn ranger_par_site(&mut self, choix: Vec<Vec<ThreadId>>) -> usize {
        let avant_fils = self.session.fils.clone();
        let avant_onglets: Vec<(TabId, ThreadId)> = self.session.onglets.iter().map(|o| (o.id, o.fil)).collect();
        let mut faits = 0;
        for liste in choix {
            let sites: Vec<Option<String>> = liste
                .iter()
                .map(|id| self.session.fils.iter().find(|f| f.id == *id).and_then(|f| weave::site_seul(f, &self.session.onglets)))
                .collect();
            if liste.len() < 2 || sites[0].is_none() || sites.iter().any(|s| *s != sites[0]) {
                continue;
            }
            let cible = liste[0];
            // Un nom donné à la main (« Amazon Panier ») est une décision : le groupe le garde.
            let nom_humain = liste
                .iter()
                .filter_map(|id| self.session.fils.iter().find(|f| f.id == *id))
                .find(|f| !f.auto_nom)
                .map(|f| f.nom.clone());
            for o in self.session.onglets.iter_mut() {
                if liste.contains(&o.fil) {
                    o.fil = cible;
                }
            }
            if let Some(f) = self.fil_mut(cible) {
                f.replie = false;
                match nom_humain {
                    Some(nom) => {
                        f.nom = nom;
                        f.auto_nom = false;
                    }
                    None => f.auto_nom = true,
                }
            }
            faits += 1;
        }
        if faits > 0 {
            self.defaire_site = Some((maintenant_ms(), avant_fils, avant_onglets));
            self.nettoyer_fils();
            self.renommer_fils_auto();
            self.marquer_modifie();
            self.pousser_etat();
        }
        faits
    }

    /// Défait le dernier « Ranger par site » : chaque onglet encore ouvert retrouve son groupe,
    /// chaque groupe son nom et sa place.
    pub(super) fn defaire_ranger_par_site(&mut self) -> bool {
        let Some((quand, fils, onglets)) = self.defaire_site.take() else { return false };
        if maintenant_ms().saturating_sub(quand) > 60_000 {
            return false;
        }
        for (id, fil) in onglets {
            if let Some(o) = self.onglet_mut(id) {
                o.fil = fil;
            }
        }
        let mut nouveaux: Vec<Fil> = fils;
        // Les groupes nés depuis (un onglet ouvert entre-temps) restent, à la fin.
        for f in self.session.fils.drain(..) {
            if !nouveaux.iter().any(|n| n.id == f.id) {
                nouveaux.push(f);
            }
        }
        self.session.fils = nouveaux;
        self.nettoyer_fils();
        self.renommer_fils_auto();
        self.marquer_modifie();
        self.pousser_etat();
        true
    }

    pub(super) fn fusionner_fils(&mut self, a: ThreadId, b: ThreadId) {
        if a == b {
            return;
        }
        for o in self.session.onglets.iter_mut() {
            if o.fil == b {
                o.fil = a;
            }
        }
        if let Some(f) = self.fil_mut(a) {
            f.auto_nom = false;
            if f.nom.trim().is_empty() {
                f.auto_nom = true;
            }
        }
        self.nettoyer_fils();
        self.renommer_fils_auto();
        self.marquer_modifie();
        self.pousser_etat();
    }

    pub(super) fn sceller_fil(&mut self, fil: ThreadId) {
        let Some(f) = self.session.fils.iter().find(|f| f.id == fil).cloned() else {
            return;
        };
        let onglets: Vec<OngletCapsule> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.fil == fil && !o.interne())
            .map(|o| OngletCapsule {
                url: o.url.clone(),
                titre: o.libelle(),
                defilement: o.defilement,
                a_lire: o.a_lire,
                vitalite: o.vitalite,
            })
            .collect();
        if onglets.is_empty() {
            self.signaler("Rien a sceller : ce fil ne contient aucune page.");
            return;
        }
        let capsule = Capsule {
            version: 1,
            nom: f.nom.clone(),
            cree_le: maintenant_ms(),
            onglets,
        };
        match self.profil.sauver_capsule(&capsule) {
            Ok(chemin) => self.signaler(&format!("Capsule « {} » : {}", capsule.nom, chemin.display())),
            Err(e) => self.signaler(&format!("Capsule impossible : {e}")),
        }
        self.pousser_etat();
    }

    pub(super) fn ouvrir_capsule(&mut self, chemin: &str) {
        let Some(capsule) = self.profil.charger_capsule(Path::new(chemin)) else {
            self.signaler("Capsule illisible.");
            return;
        };
        let now = maintenant_ms();
        let fil = self.prochain_id_fil();
        self.session
            .fils
            .push(Fil::neuf(fil, capsule.nom.clone(), now));
        let mut premier = None;
        for o in capsule.onglets {
            let id = self.prochain_id_onglet();
            let mut onglet = Onglet::neuf(id, o.url, fil, Declencheur::Capsule, now);
            onglet.titre = o.titre;
            onglet.defilement = o.defilement;
            onglet.a_lire = o.a_lire;
            onglet.vitalite = o.vitalite.clamp(0.3, 1.0);
            if premier.is_none() {
                premier = Some(id);
            }
            self.session.onglets.push(onglet);
        }
        if let Some(id) = premier {
            self.actif = Some(id);
            self.reveiller(id);
        }
        self.signaler(&format!("Capsule « {} » ouverte.", capsule.nom));
        self.marquer_modifie();
        self.pousser_etat();
    }
}
