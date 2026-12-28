//! Messages des surfaces et des pages (`traiter_ipc`).
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

/// Ce qu'une page envoie toute seule, sans geste de Clement : teinte de son icone, defilement (une
/// discussion qui s'ecrit), stockage d'une extension livree, mesures, chargement, erreurs. Rien de
/// cela ne doit refermer un menu ouvert : « couleur » fermait celui d'un onglet 200 ms apres son
/// premier clic (mesure du 2026-12-28). Un vrai clic dans la page envoie `clicPage`.
pub(super) fn message_spontane(m: &str) -> bool {
    matches!(
        m,
        "couleur" | "defilement" | "extCall" | "zapCompte" | "pret" | "hello" | "largeurPage" | "erreurUi" | "ongletActif"
    )
}

impl App {
    pub(super) fn traiter_ipc(&mut self, source: Source, corps: &str, origine: &str) {
        let Ok(v) = serde_json::from_str::<Value>(corps) else {
            return;
        };
        let Some(m) = v["m"].as_str() else { return };

        let distant = !self.source_interne(source, origine);
        let droits = Droits {
            apercu: matches!(source, Source::Apercu),
            distant,
            surface: !matches!(source, Source::Onglet(_) | Source::Apercu),
            extension: origine.starts_with("chrome-extension://"),
            signe: crate::jeton::valide(v["jeton"].as_str()),
            maj_proposee: self.maj.is_some(),
            astuce_affichee: self.aide.proposee.is_some(),
        };
        if !droits.autorise(m) {
            if distant && droits.surface {
                let debut: String = m.chars().take(40).collect();
                info!("message {debut:?} refuse : {source:?} montre {}", urls::affichage_court(origine));
            } else if distant && SIGNES.contains(&m) {
                info!("message {m} d'une page refuse : sans le jeton de Trame ({})", urls::affichage_court(origine));
            }
            return;
        }

        // Fermer le panneau des que l'utilisateur agit ailleurs que dans la barre.
        // Un clic dans la page ne retirait pas le focus de la barre (deux webviews voisines),
        // donc `window.blur` ne suffisait pas : le panneau restait ouvert par-dessus la page.
        // Sauf une infobulle du rail replie : survoler une icone n'est pas agir, et c'est justement
        // la barre qui va la dessiner dans son panneau.
        // Sauf aussi les menus que le RAIL demande a la barre de dessiner (`menuPage` au clic droit
        // sur un onglet, `menuAcces` sur un acces rapide) : ce sont des actions SUR le panneau, pas
        // « ailleurs ». Sans cette exception, le panneau se refermait — la barre retombait a 76 px —
        // et le menu s'y dessinait ecrase, avec un fond absent et une coupe au milieu de ses lignes
        // (constate par Clement le 2026-11-23, mesure : viewport 886 -> 76 au deuxieme clic).
        // Sauf enfin les MESURES et les ERREURS que la page envoie toute seule : `largeurPage` part
        // 300 ms apres `load`, puis a 2 s et 5 s, et a chaque redimensionnement (`ui/ajuster.js`) ;
        // une erreur de page peut tomber n'importe quand. Ce ne sont pas des gestes, et ils
        // refermaient le panneau au hasard : ouvert puis disparu 200 ms plus tard (mesure du
        // 2026-12-12, journal : « panneau ferme par le message « largeurPage » », banc des bulles
        // en echec deux fois sur trois).
        if self.panneau_ouvert
            && !matches!(source, Source::Barre)
            && !matches!(m, "bulle" | "menuPage" | "menuAcces")
            && !message_spontane(m)
        {
            info!("panneau ferme par le message « {m} »");
            self.panneau_ouvert = false;
            self.appliquer_geometrie();
            self.pousser_etat();
        }
        // Le panneau de droite (fenetre d'extension, ou volet « Masquer des elements ») se range
        // quand on clique ailleurs — dans la page ou dans le rail —, comme dans Chrome. Demande de
        // Clement (2026-12-09) pour le volet aussi, qui restait ouvert jusque-la. Jamais pendant le
        // choix d'un element (on clique alors DANS la page pour choisir), ni depuis la barre : son
        // bouton œil ouvre et ferme deja le volet, un clic la-bas le rouvrirait aussitot.
        let choix_en_cours = self.choix_zap.is_some() || self.selection_guet;
        if m == "clicPage"
            && (self.panneau_extension.is_some() || self.zap_ouvert)
            && matches!(source, Source::Onglet(_) | Source::Rail)
            && !choix_en_cours
        {
            self.fermer_panneau_droit();
        }
        // L'apercu se referme quand on clique dans la page dessous, comme dans Arc et Zen.
        if m == "clicPage" && self.apercu.is_some() && matches!(source, Source::Onglet(_)) {
            self.fermer_apercu();
        }

        if self.traiter_ipc_outils(source, m, &v) || self.traiter_ipc_fenetre(source, m, &v) || self.traiter_ipc_aide(m, &v) || self.traiter_ipc_rangement(m, &v) || self.traiter_ipc_depannage(m) || self.traiter_ipc_nouveautes(source, m) {
            return;
        }

        match m {
            "pret" | "hello" => self.pousser_etat(),
            "ongletActif" => self.repondre_onglet_actif(&v),
            "naviguer" => {
                let saisie = v["url"].as_str().unwrap_or("").to_string();
                self.naviguer_actif(&saisie);
            }
            // Bouton « Ouvrir à côté » du toast d'une fenêtre surgissante bloquée. Seule la barre
            // ou le rail peut le demander : une page ne doit pas pouvoir rouvrir sa propre pub.
            "surgissanteOuvrir" if matches!(source, Source::Barre | Source::Rail) => {
                if let Some((origine_onglet, url)) = self.surgissante_bloquee.take() {
                    info!("fenêtre surgissante ouverte à côté à la demande : {}", urls::domaine_enregistrable(&url));
                    if self.trouver(origine_onglet).is_some() {
                        self.ouvrir_lien_a_cote(origine_onglet, url, true);
                    } else {
                        self.ouvrir_onglet(url, Declencheur::Lien, None);
                    }
                }
            }
            // « Toujours autoriser » du même toast (2026-12-13) : le domaine entre dans la liste,
            // et la fenêtre refusée s'ouvre tout de suite. Une extension qui ouvre une fenêtre
            // depuis la page ne peut pas être distinguée d'un popunder (WebView2 ne donne pas
            // l'origine de la demande) : c'est donc l'utilisateur qui l'autorise, une fois.
            "fenetreAutoriser" if matches!(source, Source::Barre | Source::Rail) => {
                if let Some((origine_onglet, url)) = self.surgissante_bloquee.take() {
                    let site = urls::domaine_enregistrable(&url);
                    if !site.is_empty() && !self.reglages.fenetres_autorisees.iter().any(|d| d == &site) {
                        self.reglages.fenetres_autorisees.push(site.clone());
                        self.profil.sauver_reglages(&self.reglages);
                        if let Ok(mut autorisees) = self.fenetres_autorisees.lock() {
                            autorisees.insert(site.clone());
                        }
                        info!("fenetres autorisees : {site}");
                        self.signaler(&format!("Fenêtres de {site} autorisées : elles s'ouvriront désormais."));
                    }
                    if self.trouver(origine_onglet).is_some() {
                        self.ouvrir_lien_a_cote(origine_onglet, url, true);
                    } else {
                        self.ouvrir_onglet(url, Declencheur::Lien, None);
                    }
                }
            }
            "nouvelOnglet" => {
                let url = v["url"].as_str().unwrap_or("").to_string();
                let url = if url.trim().is_empty() {
                    urls::NOUVEL_ONGLET.to_string()
                } else {
                    urls::normaliser_avec(&url, &self.reglages.moteur)
                };
                // `fil` impose le groupe (le « + » d'un groupe). Sans lui, le nouvel onglet
                // rejoint le fil de l'onglet AFFICHE : un onglet neuf n'a aucun contenu, donc le
                // tissage ne pouvait pas le placer et fabriquait un groupe de plus (constate par
                // Clement le 2026-11-26 : « quand on fait ajouter en haut, ca cree un groupe et un
                // onglet »). Le tissage automatique reste pour les onglets ouverts DEPUIS une page,
                // ou il a un sens (provenance, domaine, titre).
                let fil = v["fil"].as_u64().map(|n| n as ThreadId).or_else(|| self.fil_affiche());
                self.ouvrir_onglet_dans(url, Declencheur::NouvelOnglet, None, fil);
            }
            // Deplacer un onglet dans son fil (ou dans un autre) : c'est l'ordre de
            // `session.onglets` qui ordonne le rail, et l'hote est seul juge. Meme geste que le
            // rangement des groupes, un seul message au relachement.
            "ongletDeplacer" => {
                let id = v["id"].as_u64().map(|n| n as TabId);
                let avant = v["avant"].as_u64().map(|n| n as TabId).filter(|n| *n != 0);
                let fil = v["fil"].as_u64().map(|n| n as ThreadId);
                if let Some(id) = id {
                    if crate::model::deplacer_onglet(&mut self.session, id, avant, fil) {
                        info!("onglet {id} deplace (devant {avant:?}, fil {fil:?})");
                        self.marquer_modifie();
                        self.nettoyer_fils();
                        self.pousser_etat();
                    }
                }
            }
            "fermer" => {
                if let Some(id) = v["id"].as_u64() {
                    self.fermer_onglet(id as TabId);
                }
            }
            // Fermer les AUTRES onglets du meme fil : la version fil de « fermer les autres ».
            // Fermer tout le navigateur serait une autre action, et plus dangereuse.
            "fermerAutres" => {
                if let Some(id) = v["id"].as_u64() {
                    self.fermer_autres_onglets(id as TabId);
                }
            }
            // Dupliquer : la meme adresse, dans le meme fil, juste apres l'original.
            "dupliquer" => {
                if let Some(id) = v["id"].as_u64() {
                    self.dupliquer_onglet(id as TabId);
                }
            }
            "activer" => {
                if let Some(id) = v["id"].as_u64() {
                    self.activer(id as TabId);
                }
            }
            "retour" => {
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    let _ = w.go_back();
                }
            }
            "avant" => {
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    let _ = w.go_forward();
                }
            }
            "recharger" => {
                let id = v["id"].as_u64().map(|n| n as TabId).or(self.actif);
                if let Some(w) = id.and_then(|id| self.webviews.get(&id)) {
                    let _ = w.reload();
                }
            }
            "rechargerSansCache" => {
                let id = v["id"].as_u64().map(|n| n as TabId).or(self.actif);
                if let Some(w) = id.and_then(|id| self.webviews.get(&id)) {
                    crate::moteur_ext::recharger_sans_cache(w);
                }
            }
            "reveillerFond" => {
                // Reveiller sans afficher (menu de l'onglet).
                if let Some(id) = v["id"].as_u64().map(|n| n as TabId) {
                    self.reveiller(id);
                    self.marquer_modifie();
                    self.pousser_etat();
                }
            }
            "endormir" => {
                let id = v["id"].as_u64().map(|n| n as TabId).or(self.actif);
                // L'onglet affiche ne peut pas dormir : on passe d'abord au precedent.
                if let Some(id) = id.filter(|id| Some(*id) == self.actif) {
                    match self.onglet_precedent().filter(|p| *p != id) {
                        Some(p) => self.activer(p),
                        None => {
                            self.signaler("C'est le seul onglet : il reste éveillé.");
                            return;
                        }
                    }
                }
                if let Some(id) = id {
                    if self.endormir(id) {
                        self.marquer_modifie();
                        self.pousser_etat();
                    }
                }
            }
            "endormirFroids" => {
                let mut n = 0;
                let ids: Vec<TabId> = self
                    .session
                    .onglets
                    .iter()
                    .filter(|o| o.eveille && o.vitalite < 0.5 && Some(o.id) != self.actif)
                    .map(|o| o.id)
                    .collect();
                for id in ids {
                    if self.endormir(id) {
                        n += 1;
                    }
                }
                self.signaler(&format!("{n} onglet(s) endormi(s)."));
                self.pousser_etat();
            }
            "epingler" => {
                let id = v["id"].as_u64().map(|n| n as TabId).or(self.actif);
                let oui = v["actif"].as_bool().unwrap_or(true);
                if let Some(id) = id {
                    if let Some(o) = self.onglet_mut(id) {
                        o.epingle = oui;
                        o.vitalite = 1.0;
                    }
                    info!("onglet {id} : {}", if oui { "épinglé" } else { "désépinglé" });
                    self.marquer_modifie();
                    self.pousser_etat();
                }
            }
            "ancrer" => {
                let id = v["id"].as_u64().map(|n| n as TabId).or(self.actif);
                let actif = v["actif"].as_bool().unwrap_or(true);
                if let Some(id) = id {
                    if let Some(o) = self.onglet_mut(id) {
                        o.ancre = actif;
                        if actif {
                            o.vitalite = 1.0;
                        }
                    }
                    self.marquer_modifie();
                    self.pousser_etat();
                }
            }
            "alire" => {
                let id = v["id"].as_u64().map(|n| n as TabId).or(self.actif);
                let actif = v["actif"].as_bool().unwrap_or(true);
                if let Some(id) = id {
                    if let Some(o) = self.onglet_mut(id) {
                        o.a_lire = actif;
                    }
                    self.marquer_modifie();
                    self.pousser_etat();
                }
            }
            "filRenommer" => {
                let id = v["id"].as_u64().map(|n| n as ThreadId);
                let nom = v["nom"].as_str().unwrap_or("").trim().to_string();
                if let (Some(id), false) = (id, nom.is_empty()) {
                    if let Some(f) = self.fil_mut(id) {
                        f.nom = nom;
                        f.auto_nom = false;
                    }
                    self.marquer_modifie();
                    self.pousser_etat();
                }
            }
            "filReplier" => {
                let id = v["id"].as_u64().map(|n| n as ThreadId);
                let replie = v["replie"].as_bool().unwrap_or(false);
                if let Some(id) = id {
                    if let Some(f) = self.fil_mut(id) {
                        f.replie = replie;
                    }
                    self.marquer_modifie();
                    self.pousser_etat();
                }
            }
            "filDeplacer" => {
                // Ranger les groupes : `avant` est le fil devant lequel poser, 0 (ou absent)
                // voulant dire « en dernier » — meme convention que `fil: 0` de « tisser ».
                let id = v["id"].as_u64().map(|n| n as ThreadId);
                let avant = v["avant"]
                    .as_u64()
                    .map(|n| n as ThreadId)
                    .filter(|n| *n != 0);
                if let Some(id) = id {
                    if self.session.deplacer_fil(id, avant) {
                        self.marquer_modifie();
                        self.pousser_etat();
                    }
                }
            }
            "tisser" => {
                let onglet = v["onglet"].as_u64().map(|n| n as TabId);
                let fil = v["fil"].as_u64().map(|n| n as ThreadId);
                if let (Some(onglet), Some(fil)) = (onglet, fil) {
                    self.deplacer_vers_fil(onglet, fil);
                }
            }
            "voletFavoris" => {
                let ouvert = v["ouvert"].as_bool();
                self.volet_favoris(ouvert);
            }
            "rangerParSite" => {
                let choix: Vec<Vec<ThreadId>> = v["groupes"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .filter_map(|g| g.as_array())
                            .map(|g| g.iter().filter_map(|n| n.as_u64()).map(|n| n as ThreadId).collect())
                            .collect()
                    })
                    .unwrap_or_default();
                let n = self.ranger_par_site(choix);
                info!("ranger par site : {n} site(s) rassemble(s)");
            }
            // Le filtre du rail passe sa recherche à la Couture (historique, favoris, pages lues).
            "coutureAvec" => {
                let q = v["q"].as_str().unwrap_or("").chars().take(200).collect::<String>();
                if let Some(w) = &self.barre {
                    let texte = serde_json::to_string(&q).unwrap_or_else(|_| "\"\"".to_string());
                    let _ = w.focus();
                    let _ = w.evaluate_script(&format!("window.trame && window.trame.focusCouture({texte})"));
                }
            }
            "rangerParSiteDefaire" => {
                if !self.defaire_ranger_par_site() {
                    self.signaler("Trop tard pour défaire ce rangement.");
                }
            }
            "fusionner" => {
                let a = v["a"].as_u64().map(|n| n as ThreadId);
                let b = v["b"].as_u64().map(|n| n as ThreadId);
                if let (Some(a), Some(b)) = (a, b) {
                    self.fusionner_fils(a, b);
                    self.signaler("Fils tisses ensemble.");
                }
            }
            "filFermer" => {
                if let Some(fil) = v["id"].as_u64().map(|n| n as ThreadId) {
                    let ids: Vec<TabId> = self
                        .session
                        .onglets
                        .iter()
                        .filter(|o| o.fil == fil && !o.epingle)
                        .map(|o| o.id)
                        .collect();
                    for id in ids {
                        self.fermer_onglet(id);
                    }
                }
            }
            "trame" => self.basculer_trame(),
            "panneau" => {
                let ouvert = v["open"].as_bool().unwrap_or(false);
                // Rendu dans l'etat : la barre y reconnait une fermeture anterieure a son ouverture.
                if let Some(n) = v["n"].as_u64() {
                    self.panneau_numero = n;
                }
                // Colonne du menu des extensions (sinon : toute la largeur).
                let zone = match (v["zone"]["x"].as_f64(), v["zone"]["l"].as_f64()) {
                    (Some(x), Some(l)) if l > 10.0 => Some((x, l, v["zone"]["y"].as_f64().unwrap_or(0.0).max(0.0))),
                    _ => None,
                };
                // La zone decide AUSSI de la hauteur de la barre (sans zone : plafond de 72 %).
                // Ne refaire que la decoupe (`superposer`) laissait la barre a 72 % quand la zone
                // revenait avec une hauteur identique — rouvrir le meme menu d'onglet le coupait
                // net a mi-hauteur (constat de Clement, 2026-11-23, 0.4.57).
                if zone != self.panneau_zone {
                    self.panneau_zone = zone;
                    if ouvert && self.panneau_ouvert {
                        self.appliquer_geometrie();
                    }
                }
                // Hauteur demandee par l'interface : elle mesure son contenu, ce qui evite un
                // grand bloc vide sous une liste courte. Bornee pour ne pas manger la page — sauf
                // le menu d'un onglet pose bas dans le rail : il descend jusqu'au bas de la fenetre
                // (la region ne decoupe que lui, la page reste visible autour).
                let posee_bas = zone.map(|z| z.2 > 0.0).unwrap_or(false);
                let plafond = if posee_bas {
                    let fenetre = self.window.inner_size().height as f64 / self.window.scale_factor();
                    fenetre.max(780.0)
                } else {
                    780.0
                };
                let hauteur = v["hauteur"]
                    .as_f64()
                    .map(|h| h.clamp(150.0, plafond))
                    .unwrap_or(self.panneau_hauteur);
                let change = ouvert != self.panneau_ouvert || (ouvert && (hauteur - self.panneau_hauteur).abs() > 1.0);
                if change {
                    self.panneau_ouvert = ouvert;
                    if ouvert {
                        self.panneau_hauteur = hauteur;
                    }
                    self.appliquer_geometrie();
                    self.pousser_etat();
                }
            }
            "rail" => {
                self.rail_replie = !self.rail_replie;
                self.appliquer_geometrie();
                self.marquer_modifie();
                self.pousser_etat();
            }
            "requete" => {
                let rid = v["rid"].as_u64().unwrap_or(0);
                let q = v["q"].as_str().unwrap_or("").to_string();
                let mut items = search::classer(
                    &q,
                    &self.session.onglets,
                    &self.session.fils,
                    &self.historique,
                    maintenant_ms(),
                );
                let propre = q.trim().to_string();
                let commandes_demandees = propre.starts_with('>');
                // « ? mots » : seulement la memoire de lecture (resultats envoyes a part).
                let lectures_seules = propre.starts_with('?');
                if lectures_seules {
                    items.clear();
                } else {
                    items.extend(self.resultats_favoris(&propre));
                    items.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
                    items.truncate(14);
                }
                if !commandes_demandees {
                    self.chercher_dans_lectures(rid, propre.trim_start_matches('?').trim(), lectures_seules);
                }

                // Toujours proposer l'action de navigation en tete : taper « youtube » doit
                // offrir d'y aller (ou de chercher), pas repondre « rien trouve ». C'est le
                // role d'une barre d'adresse, et c'est ce qui manquait.
                if !propre.is_empty() && !commandes_demandees && !lectures_seules {
                    let url = urls::normaliser_avec(&propre, &self.reglages.moteur);
                    let moteur = urls::moteur(&self.reglages.moteur);
                    let prefixe = moteur.gabarit.split("{q}").next().unwrap_or("");
                    let est_recherche = !prefixe.is_empty() && url.starts_with(prefixe);
                    let titre = if est_recherche {
                        format!("Chercher « {propre} » sur {}", moteur.nom)
                    } else {
                        format!("Aller sur {}", urls::affichage_court(&url))
                    };
                    items.insert(
                        0,
                        search::Resultat {
                            genre: "navigation".to_string(),
                            id: url.clone(),
                            titre,
                            sous_titre: urls::affichage_court(&url),
                            score: 10.0,
                            action: json!({"type": "navigation", "url": url}),
                        },
                    );
                }

                // Les commandes ne s'affichent plus d'elles-memes sous une barre vide (elles
                // masquaient tout, constate le 2026-11-22) : « > » dans la barre, ou clic droit
                // sur le logo du rail (`menuCommandes`).
                if commandes_demandees {
                    let mut cmds = search::commandes(&q);
                    cmds.append(&mut items);
                    items = cmds;
                }

                // L'aide (`ui/notice.js`) : une question passe en tete, avant meme d'aller ou de
                // chercher (« écran en deux ») ; un simple mot qui rappelle une fiche la met en
                // fin de liste, sans gener la navigation.
                if !commandes_demandees && !lectures_seules {
                    let aide = crate::aide::resultats_couture(&propre);
                    if !aide.is_empty() {
                        // En tete : une question, ou plusieurs mots qui designent nettement une
                        // fiche (« split écran »). Un mot seul (« split ») reste en fin de liste.
                        let nette = aide[0].score >= 0.85 && propre.split_whitespace().count() >= 2;
                        if crate::aide::est_question(&propre) || nette {
                            items.splice(0..0, aide);
                        } else {
                            items.extend(aide.into_iter().take(1));
                        }
                    }
                }
                let reponse = json!({
                    "rid": rid,
                    "q": q,
                    "items": items.iter().map(|r| json!({
                        "genre": r.genre, "id": r.id, "titre": r.titre,
                        "sousTitre": r.sous_titre, "action": r.action,
                    })).collect::<Vec<_>>(),
                });
                let js = format!(
                    "window.trame && window.trame.resultats({})",
                    reponse
                );
                self.eval_sur(source, &js);
            }
            "ouvrir" => {
                if let Some(action) = v.get("action") {
                    self.ouvrir_action(action);
                }
            }
            "extensionsRecharger" => {
                self.extensions = extensions::charger(&self.profil.dossier_extensions());
                self.appliquer_etat_extensions();
                self.signaler(&format!("{} extension(s) chargee(s).", self.extensions.len()));
                self.pousser_etat();
            }
            "dossierExtensions" => {
                let dossier = self.profil.dossier_extensions();
                let _ = std::process::Command::new("explorer").arg(&dossier).spawn();
                self.signaler(&format!("Dossier des extensions : {}", dossier.display()));
            }
            "extensionCreer" => self.creer_extension(),
            "dossierExtensionsChrome" => {
                let dossier = self.extensions_chrome.clone();
                let _ = std::process::Command::new("explorer").arg(&dossier).spawn();
                self.signaler(&format!("Extensions Chrome : {}", dossier.display()));
            }
            "chromeOuvrir" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                let page = v["page"].as_str().unwrap_or("").trim_start_matches('/').to_string();
                if id.is_empty() || page.is_empty() {
                    return;
                }
                let url = format!("chrome-extension://{id}/{page}");
                info!("ouverture de l'interface d'extension : {url}");
                self.ouvrir_onglet(url, Declencheur::NouvelOnglet, None);
            }
            // ---------------------------------------------------- installateur d'extensions
            //
            // Trois entrees, un seul chemin : telecharger ou lire un fichier, retirer l'en-tete
            // du CRX, decompresser, verifier le manifeste, mettre en place. WebView2 ne sait
            // rien faire de tout cela : il ne lit que des dossiers deja decompresses.
            "chromeInstallerMagasin" => {
                let saisie = v["saisie"].as_str().unwrap_or("").to_string();
                self.installer_extension_magasin(&saisie);
            }
            "chromeInstallerFichier" => {
                // Deux possibilites : un chemin deja connu (test, glisser-deposer) ou le
                // selecteur de Windows.
                let chemin = v["chemin"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from);
                self.lancer_installation(installation::Demande::Fichier {
                    chemin,
                    source: "fichier".into(),
                });
            }
            "chromeMettreAJour" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if !id.is_empty() {
                    self.lancer_installation(installation::Demande::Magasin {
                        id,
                        source: "magasin".into(),
                    });
                }
            }
            "chromeDesactiver" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if !id.is_empty() {
                    self.desactiver_chrome(&id);
                }
            }
            "chromeReactiver" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if !id.is_empty() {
                    self.reactiver_chrome(&id);
                }
            }
            "chromeDesinstaller" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if id.is_empty() {
                    return;
                }
                let nom = self.nom_extension_chrome(&id);
                self.noms_en_attente.insert(id.clone(), nom);
                let dossiers = self.dossiers_extensions_chrome();
                match extensions_chrome::desinstaller(&dossiers, &id) {
                    Ok(ou) => {
                        info!("extension desinstallee : {id} -> {}", ou.display());
                        // Elle quitte aussi toutes les cloisons qui l'utilisaient.
                        let fils: Vec<ThreadId> = self
                            .session
                            .fils
                            .iter_mut()
                            .filter_map(|f| {
                                let c = f.cloison.as_mut()?;
                                let avant = c.extensions.len();
                                c.extensions.retain(|e| e != &id);
                                (c.extensions.len() != avant).then_some(f.id)
                            })
                            .collect();
                        for fil in fils {
                            if let Some(w) = self.webview_de_cloison(fil) {
                                crate::moteur_ext::retirer(w, self.proxy.clone(), &id, "");
                            }
                            self.marquer_modifie();
                        }
                        self.deplier_extension_epinglee(&id);
                        self.fermer_panneau_si_extension(&id);
                        self.operer_moteur(&id, OperationMoteur::Retirer);
                    }
                    Err(e) => self.signaler(&format!("Désinstallation impossible : {e}")),
                }
                self.invalider_extensions_chrome();
                self.pousser_etat();
            }
            "chromeEpingler" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if id.is_empty() {
                    return;
                }
                let deja = self.reglages.extensions_epinglees.iter().any(|e| e == &id);
                if deja {
                    self.reglages.extensions_epinglees.retain(|e| e != &id);
                    info!("extension depinglee : {id}");
                } else {
                    self.reglages.extensions_epinglees.push(id.clone());
                    info!("extension epinglee : {id}");
                }
                self.profil.sauver_reglages(&self.reglages);
                self.pousser_etat();
            }
            "chromePopup" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if id.is_empty() {
                    return;
                }
                if self.panneau_extension.as_deref() == Some(id.as_str()) {
                    self.fermer_panneau_droit();
                    // Le focus revient a la page, comme dans Chrome : sans cela, le moteur tenait
                    // la fenetre fermee pour l'onglet actif (Bitwarden, 2026-12-28). Pas quand un
                    // menu de la barre prend sa place : perdre le focus le refermerait.
                    if !v["menu"].as_bool().unwrap_or(false) {
                        if let Some(w) = self.actif.and_then(|a| self.webviews.get(&a)) {
                            let _ = w.focus();
                        }
                    }
                } else {
                    self.ouvrir_popup_extension(&id);
                }
            }
            "chromeScan" => {
                self.chrome_disponibles = scanner_navigateurs(&self.extensions_chrome);
                info!(
                    "extensions Chromium trouvees : {}",
                    self.chrome_disponibles.len()
                );
                self.signaler(&format!(
                    "{} extension(s) trouvée(s) dans Chrome/Edge.",
                    self.chrome_disponibles.len()
                ));
                self.pousser_etat();
            }
            "chromeInstaller" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                let chemin = v["chemin"].as_str().unwrap_or("").to_string();
                if id.is_empty() || chemin.is_empty() {
                    return;
                }
                let destination = self.extensions_chrome.join(&id);
                let source = PathBuf::from(&chemin);
                if !source.is_dir() {
                    self.signaler("Dossier source introuvable.");
                    return;
                }
                // On ne supprime rien : on recopie par-dessus. Un fichier devenu inutile dans
                // une ancienne version peut rester, ce n'est pas grave pour une extension Chargee.
                match extensions_chrome::copier_arbre(&source, &destination) {
                    Ok(()) => {
                        info!("extension Chrome importee : {id} <- {}", source.display());
                        extensions_chrome::noter_source(self.profil.racine(), &id, "import");
                        self.invalider_extensions_chrome();
                        self.operer_moteur(&id, OperationMoteur::Charger);
                    }
                    Err(e) => {
                        alerte!("import de {id} impossible : {e}");
                        self.signaler(&format!("Import impossible : {e}"));
                    }
                }
                self.chrome_disponibles = scanner_navigateurs(&self.extensions_chrome);
                self.pousser_etat();
            }
            "moteur" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if !id.is_empty() {
                    self.reglages.moteur = id.clone();
                    self.profil.sauver_reglages(&self.reglages);
                    let nom = urls::moteur(&id).nom;
                    info!("moteur de recherche choisi : {nom}");
                    self.signaler(&format!("Moteur de recherche : {nom}"));
                    self.pousser_etat();
                }
            }
            "barreExtensions" => {
                let visible = v["visible"].as_bool().unwrap_or(true);
                if visible != self.reglages.barre_extensions {
                    self.reglages.barre_extensions = visible;
                    self.profil.sauver_reglages(&self.reglages);
                    self.appliquer_geometrie();
                    self.pousser_etat();
                }
            }
            // Accélération matérielle : enregistrée tout de suite, appliquée au prochain démarrage
            // (l'interface propose de redémarrer).
            "accelerationMaterielle" => {
                let actif = v["actif"].as_bool().unwrap_or(!self.reglages.acceleration_materielle);
                if actif != self.reglages.acceleration_materielle {
                    self.reglages.acceleration_materielle = actif;
                    self.profil.sauver_reglages(&self.reglages);
                    info!("réglage : accélération matérielle {}", if actif { "allumée" } else { "coupée" });
                    self.pousser_etat();
                }
            }
            "pleinEcran" => {
                if let Some(mode) = v["mode"].as_str().filter(|m| ["page", "fenetre", "ecran"].contains(m)) {
                    self.reglages.plein_ecran = mode.to_string();
                    self.profil.sauver_reglages(&self.reglages);
                    self.pousser_etat();
                }
            }
            // Portier « tunnel obligatoire » : le reglage se pose, et le portier se met a jour
            // tout de suite (sans attendre le battement suivant).
            "tunnelOblige" => {
                let actif = v["actif"].as_bool().unwrap_or(!self.reglages.tunnel_oblige);
                self.reglages.tunnel_oblige = actif;
                self.profil.sauver_reglages(&self.reglages);
                self.verifier_tunnel(true);
                let message = if !actif {
                    "Tunnel plus exigé.".to_string()
                } else if let Some(nom) = self.tunnel.clone() {
                    format!("Tunnel exigé — tunnel détecté : {nom}.")
                } else {
                    "Tunnel exigé : aucun tunnel détecté, la navigation vers les sites est bloquée.".to_string()
                };
                self.signaler(&message);
                self.pousser_etat();
            }
            // Serveur MCP : la porte par laquelle une IA LIT Trame (aucun outil n'ecrit).
            "mcpActiver" => {
                let actif = v["actif"].as_bool().unwrap_or(!self.reglages.mcp_actif);
                self.basculer_mcp(actif);
            }
            "mcpCloisons" => {
                let actif = v["actif"].as_bool().unwrap_or(!self.reglages.mcp_cloisons);
                self.reglages.mcp_cloisons = actif;
                self.profil.sauver_reglages(&self.reglages);
                let message = if actif {
                    "Les fils cloisonnés sont désormais lisibles par l'IA."
                } else {
                    "Les fils cloisonnés ne sont plus lisibles par l'IA."
                };
                self.signaler(message);
                self.pousser_etat();
            }
            // Second interrupteur : « l'IA peut agir » (ouvrir, afficher, reveiller, endormir,
            // sceller). Jamais allume par autre chose que ce clic.
            "mcpActions" => {
                let actif = v["actif"].as_bool().unwrap_or(!self.reglages.mcp_actions);
                self.basculer_mcp_actions(actif);
            }
            // Le jeton n'est pas dans l'etat pousse (il ne defile pas dans l'interface) : la page
            // des reglages le demande, et seulement quand Clement clique « Afficher ».
            "mcpJeton" => {
                let jeton = self.jeton_mcp();
                let js = format!(
                    "window.trame && window.trame.mcpJeton({})",
                    serde_json::to_string(&jeton).unwrap_or_else(|_| "\"\"".to_string())
                );
                self.eval_sur(source, &js);
            }
            // Le bouton du message « Serveur MCP ouvert » : amener Clement sur le groupe.
            "mcpReglages" => self.ouvrir_reglages_sur(Some("groupe-ia")),
            // Import d'une configuration WireGuard : c'est la seule partie du VPN integre qui ne
            // demande aucun droit administrateur (lire, valider, garder la cle chiffree).
            // `chemin` est fourni par l'interface quand un test l'impose ; sinon on ouvre le
            // selecteur de Windows.
            "tunnelImporter" => {
                let choisi = match v["chemin"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                    Some(chemin) => Some(chemin),
                    None => match crate::systeme::choisir_fichier(
                        "Configuration de tunnel (WireGuard .conf, OpenVPN .ovpn)",
                        "Configurations de tunnel (*.conf;*.ovpn)|*.conf;*.ovpn|WireGuard (*.conf)|*.conf|OpenVPN (*.ovpn)|*.ovpn|Tous les fichiers|*.*",
                    ) {
                        Ok(choix) => choix,
                        Err(e) => {
                            alerte!("tunnel : selecteur de fichier indisponible ({e})");
                            None
                        }
                    },
                };
                if let Some(chemin) = choisi {
                    // Deux formats désormais : le `.conf` de WireGuard, et le `.ovpn` d'OpenVPN.
                    // On les distingue au contenu, pas à l'extension (les fournisseurs nomment
                    // leurs fichiers comme ils veulent).
                    match std::fs::read_to_string(&chemin) {
                        Ok(texte) if crate::ovpn::ressemble_a_un_profil(&texte) => {
                            let nom = std::path::Path::new(&chemin)
                                .file_stem()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "OpenVPN".to_string());
                            // Identifiants s'ils sont fournis par l'interface ; sinon le moteur
                            // dira qu'il en faut, et le message le dira à l'écran.
                            let identifiants = match (
                                v["utilisateur"].as_str().map(|s| s.to_string()),
                                v["motdepasse"].as_str().map(|s| s.to_string()),
                            ) {
                                (Some(u), Some(p)) if !u.trim().is_empty() => Some((u, p)),
                                _ => None,
                            };
                            let fournis = identifiants.is_some();
                            match crate::tunnel::enregistrer_ovpn(self.profil.racine(), &nom, &texte, identifiants) {
                                Ok(id) => {
                                    info!("tunnel : profil OpenVPN importe dans tunnels/{id} ({nom})");
                                    self.tunnel_actif = crate::tunnel::charger_active(self.profil.racine());
                                    self.tunnel_importe_le = crate::log::maintenant_ms();
                                    // Un profil NordVPN (auth-user-pass) ne monte pas sans ses
                                    // identifiants de service : le dire tout de suite plutôt que de
                                    // laisser l'utilisateur devant un échec de connexion.
                                    let demande_identifiants =
                                        crate::ovpn::valider(&texte).map(|r| !r.autologin).unwrap_or(false);
                                    if demande_identifiants && !fournis {
                                        self.signaler(
                                            "Profil OpenVPN importé, mais il demande les identifiants de \
                                             service : remplir les deux champs puis réimporter le même fichier.",
                                        );
                                    } else {
                                        self.signaler(&format!("Profil OpenVPN importé : {nom}"));
                                    }
                                }
                                Err(e) => {
                                    alerte!("tunnel : profil OpenVPN refuse ({e})");
                                    self.signaler(&format!("Profil OpenVPN refusé : {e}"));
                                }
                            }
                        }
                        Ok(texte) => match crate::tunnel::lire(&texte) {
                            Ok(mut config) => {
                                config.nom = std::path::Path::new(&chemin)
                                    .file_stem()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .filter(|n| !n.trim().is_empty())
                                    .unwrap_or_else(|| "Tunnel".to_string());
                                match crate::tunnel::enregistrer(self.profil.racine(), &config) {
                                    Ok(id) => {
                                        let resume = config.resume();
                                        info!("tunnel : configuration importee dans tunnels/{id} ({resume})");
                                        self.tunnel_actif = crate::tunnel::charger_active(self.profil.racine());
                                        self.tunnel_importe_le = crate::log::maintenant_ms();
                                        self.signaler(&format!("Tunnel importé : {resume}"));
                                    }
                                    Err(e) => {
                                        alerte!("tunnel : enregistrement impossible ({e})");
                                        self.signaler(&format!("Tunnel : enregistrement impossible ({e})"));
                                    }
                                }
                            }
                            Err(e) => {
                                alerte!("tunnel : configuration refusee ({e})");
                                self.signaler(&format!("Tunnel refusé : {e}"));
                            }
                        },
                        Err(e) => {
                            alerte!("tunnel : lecture impossible ({e})");
                            self.signaler(&format!("Tunnel : lecture impossible ({e})"));
                        }
                    }
                }
                self.pousser_etat();
            }
            // « Utiliser » : une autre configuration devient celle qui se monte au demarrage.
            // Rien ne change a chaud (le mandataire est pose a la creation de la webview) :
            // l'interface propose le redemarrage, comme pour l'armement du portier.
            "tunnelChoisir" => {
                let id = v["id"].as_str().unwrap_or("").trim().to_string();
                match crate::tunnel::definir_actif(self.profil.racine(), &id) {
                    Ok(()) => match crate::tunnel::charger_configuration(self.profil.racine(), &id) {
                        Some(config) => {
                            info!("tunnel : configuration active -> {id}");
                            self.tunnel_actif = Some(config);
                            self.signaler("Tunnel choisi : il sera monté au prochain démarrage.");
                        }
                        None => {
                            alerte!("tunnel : configuration {id} illisible");
                            self.signaler("Tunnel : cette configuration est illisible (clé ?).");
                        }
                    },
                    Err(e) => {
                        alerte!("tunnel : choix impossible ({e})");
                        self.signaler(&format!("Tunnel : choix impossible ({e})"));
                    }
                }
                self.pousser_etat();
            }
            // « Supprimer » une configuration precise : sa cle disparait, les autres restent.
            // « Enregistrer » les identifiants de service d'un profil OpenVPN : le geste qui
            // manquait (les champs ne servaient qu'à l'import). Ils sont chiffrés par DPAPI, comme
            // le profil, et la configuration active est visée par défaut.
            "tunnelIdentifiants" => {
                let id = v["id"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .or_else(|| crate::tunnel::actif(self.profil.racine()));
                let utilisateur = v["utilisateur"].as_str().unwrap_or("").trim().to_string();
                let motdepasse = v["motdepasse"].as_str().unwrap_or("").to_string();
                match id {
                    Some(id) => match crate::tunnel::enregistrer_identifiants(
                        self.profil.racine(),
                        &id,
                        &utilisateur,
                        &motdepasse,
                    ) {
                        Ok(()) => {
                            info!("tunnel : identifiants enregistres pour {id} (chiffres)");
                            self.tunnel_actif = crate::tunnel::charger_active(self.profil.racine());
                            self.tunnel_importe_le = crate::log::maintenant_ms();
                            self.signaler("Identifiants enregistrés (chiffrés) : redémarre Trame pour les utiliser.");
                        }
                        Err(e) => {
                            alerte!("tunnel : identifiants non enregistres ({e})");
                            self.signaler(&format!("Identifiants non enregistrés : {e}"));
                        }
                    },
                    None => self.signaler("Aucune configuration active : importer d'abord un profil."),
                }
                self.pousser_etat();
            }
            "tunnelSupprimer" => {
                let id = v["id"].as_str().unwrap_or("").trim().to_string();
                match crate::tunnel::supprimer(self.profil.racine(), &id) {
                    Ok(()) => {
                        info!("tunnel : configuration {id} supprimee");
                        self.tunnel_actif = crate::tunnel::charger_active(self.profil.racine());
                        self.signaler("Configuration supprimée : sa clé a été effacée.");
                    }
                    Err(e) => {
                        alerte!("tunnel : suppression impossible ({e})");
                        self.signaler(&format!("Tunnel : suppression impossible ({e})"));
                    }
                }
                self.pousser_etat();
            }
            // Ancien nom du meme geste : « Oublier » ne visait qu'une configuration, il vise
            // maintenant celle qui est active. Garde pour les interfaces deja ouvertes.
            "tunnelOublier" => {
                let id = v["id"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
                let cible = id.or_else(|| crate::tunnel::actif(self.profil.racine()));
                match cible {
                    Some(id) => match crate::tunnel::supprimer(self.profil.racine(), &id) {
                        Ok(()) => {
                            info!("tunnel : configuration {id} oubliee");
                            self.tunnel_actif = crate::tunnel::charger_active(self.profil.racine());
                            self.signaler("Tunnel oublié : la clé a été effacée.");
                        }
                        Err(e) => self.signaler(&format!("Tunnel : suppression impossible ({e})")),
                    },
                    None => self.signaler("Aucune configuration de tunnel à oublier."),
                }
                self.pousser_etat();
            }
            // « Réessayer » depuis la page du tunnel : on relit l'état du réseau, et on ouvre la
            // page demandee si le tunnel est enfin la.
            "tunnelReessayer" => {
                let cible = v["url"].as_str().unwrap_or("").trim().to_string();
                self.verifier_tunnel(true);
                match (self.tunnel.clone(), cible.is_empty()) {
                    (Some(nom), false) => {
                        info!("tunnel {nom} : reprise de {cible}");
                        if let Some(id) = self.actif {
                            self.naviguer_dedans(id, cible);
                        }
                    }
                    (Some(nom), true) => self.signaler(&format!("Tunnel détecté : {nom}.")),
                    (None, _) => self.signaler("Toujours aucun tunnel : rien ne s'ouvre."),
                }
                self.pousser_etat();
            }
            // Redemarrage demande par l'interface. Deux cas : le tunnel integre (son mandataire
            // est pose sur la webview a sa creation, donc un changement ne s'applique qu'au
            // demarrage suivant) et la restauration d'une sauvegarde. On lance le nouveau Trame
            // — il attendra la fin de celui-ci — puis on quitte PROPREMENT : la session est
            // ecrite comme a la fermeture, et les onglets reviennent.
            "redemarrerTrame" => self.redemarrer_trame(),
            "veilleAuto" => {
                self.reglages.veille_auto = v["actif"].as_bool().unwrap_or(true);
                self.profil.sauver_reglages(&self.reglages);
                self.signaler(&format!(
                    "Mise en veille automatique : {}",
                    if self.reglages.veille_auto { "activée" } else { "désactivée" }
                ));
                self.pousser_etat();
            }
            "filCloisonner" => {
                let fil = v["fil"].as_u64().unwrap_or(0) as ThreadId;
                let oui = v["actif"].as_bool().unwrap_or(true);
                if fil != 0 {
                    self.cloisonner_fil(fil, oui);
                }
            }
            "cloisonExtension" => {
                let fil = v["fil"].as_u64().unwrap_or(0) as ThreadId;
                let id = v["id"].as_str().unwrap_or("").to_string();
                let oui = v["actif"].as_bool().unwrap_or(true);
                if fil != 0 && !id.is_empty() {
                    self.cloison_extension(fil, &id, oui);
                }
            }
            "navigateurParDefaut" => {
                // Windows interdit qu'un programme se declare lui-meme navigateur par defaut : on
                // ouvre la page des Parametres consacree a Trame, ou l'utilisateur choisit.
                info!("ouverture des Parametres de Windows (applications par defaut)");
                // La page de Trame d'abord ; si Windows ne la connait pas, la liste generale.
                if !crate::externe::ouvrir_uri("ms-settings:defaultapps?registeredAppUser=Trame")
                    && !crate::externe::ouvrir_uri("ms-settings:defaultapps")
                {
                    alerte!("Parametres de Windows : ouverture impossible");
                }
                self.signaler("Dans les Paramètres, cliquez « Définir par défaut » en haut de la page de Trame.");
            }
            "etatParDefaut" => self.verifier_par_defaut(),
            "confidentialite" => {
                // Un seul message pour les reglages de confidentialite et de pause : chaque champ
                // present est applique et enregistre.
                if let Some(b) = v["nettoyerAdresses"].as_bool() {
                    self.reglages.nettoyer_adresses = b;
                }
                if let Some(b) = v["garderAffiliation"].as_bool() {
                    self.reglages.garder_affiliation = b;
                }
                if let Some(b) = v["pauseOnglets"].as_bool() {
                    self.reglages.pause_onglets = b;
                    if !b {
                        // Tout ce qui etait en pause reprend.
                        for id in self.en_pause.drain().collect::<Vec<_>>() {
                            if let Some(w) = self.webviews.get(&id) {
                                crate::moteur_ext::reprendre(w);
                            }
                        }
                        self.pause_demandee.clear();
                    }
                }
                if let Some(n) = v["antiPistage"].as_str() {
                    if matches!(n, "aucune" | "equilibree" | "stricte") {
                        self.reglages.anti_pistage = n.to_string();
                        self.appliquer_anti_pistage(None);
                        // Les cloisons vivantes aussi.
                        let vues: Vec<TabId> = self
                            .session
                            .onglets
                            .iter()
                            .filter(|o| self.cloison_du_fil(o.fil).is_some())
                            .map(|o| o.id)
                            .collect();
                        for id in vues {
                            if let Some(w) = self.webviews.get(&id) {
                                let _ = crate::moteur_ext::niveau_pistage(w, n);
                            }
                        }
                    }
                }
                self.appliquer_nettoyage();
                self.profil.sauver_reglages(&self.reglages);
                info!(
                    "confidentialite : nettoyage {} (affiliation {}), anti-pistage {}, pause {}",
                    self.reglages.nettoyer_adresses,
                    self.reglages.garder_affiliation,
                    self.reglages.anti_pistage,
                    self.reglages.pause_onglets
                );
                self.pousser_etat();
            }
            "budgetAuto" => {
                self.reglages.budget_auto = v["actif"].as_bool().unwrap_or(true);
                self.profil.sauver_reglages(&self.reglages);
                self.budget_memoire = None;
                self.signaler(&format!(
                    "Onglets ouverts selon la mémoire libre : {}",
                    if self.reglages.budget_auto { "activé" } else { "désactivé" }
                ));
                self.pousser_etat();
            }
            "memoireBasse" => {
                self.reglages.memoire_basse = v["actif"].as_bool().unwrap_or(true);
                self.profil.sauver_reglages(&self.reglages);
                // Coupee : tout repasse en normal tout de suite ; allumee : au prochain delai.
                self.ajuster_memoire(maintenant_ms());
                self.signaler(&format!(
                    "Mémoire basse des onglets cachés : {}",
                    if self.reglages.memoire_basse { "activée" } else { "désactivée" }
                ));
                self.pousser_etat();
            }
            "budget" => {
                if let Some(n) = v["valeur"].as_u64() {
                    let avant = self.reglages.budget_borne();
                    self.reglages.budget = (n as u32).clamp(2, 16);
                    self.profil.sauver_reglages(&self.reglages);
                    info!("budget de webviews : {avant} -> {}", self.reglages.budget_borne());
                    self.pousser_etat();
                }
            }
            "ouvrirReglages" => self.ouvrir_reglages_sur(v["rubrique"].as_str()),
            "zap" => self.basculer_zap(),
            "zapChoisir" => self.demarrer_selecteur(),
            "zapChoixFini" => self.fin_choix_zap(),
            "zapChoisi" if self.selection_guet => {
                self.selection_guet = false;
                let selecteur = v["selecteur"].as_str().unwrap_or("").to_string();
                if let Source::Onglet(id) = source {
                    self.lire_element_pour_guet(id, selecteur);
                }
            }
            "zapChoisi" => {
                let selecteur = v["selecteur"].as_str().unwrap_or("").to_string();
                let domaine = match source {
                    Source::Onglet(id) => self.trouver(id).map(|o| o.domaine()).unwrap_or_default(),
                    _ => self.domaine_actif(),
                };
                // Le libelle vient de la page : borne, sans retour a la ligne.
                let libelle: String = v["libelle"]
                    .as_str()
                    .unwrap_or("choisi dans la page")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(80)
                    .collect();
                let texte: String = v["texte"].as_str().unwrap_or("").trim().chars().take(80).collect();
                // Action et parametre viennent aussi de la page : action connue seulement, valeur
                // bornee et sans caractere de controle (le CSS de `style` est filtre a part).
                let action = v["action"].as_str().unwrap_or("").to_string();
                if !crate::model::ACTIONS_ZAP.iter().any(|(a, _)| *a == action) {
                    return;
                }
                let valeur: String = v["valeur"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                let titre: String = v["titre"]
                    .as_str()
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(80)
                    .collect();
                let selecteur = selecteur.trim().to_string();
                if selecteur.is_empty() {
                    return;
                }
                let regle = RegleZap {
                    texte,
                    titre,
                    action,
                    valeur,
                    ..RegleZap::nouvelle(&domaine, &selecteur, &libelle)
                };
                let remplace = v["remplace"].as_u64().map(|n| n as usize).filter(|i| *i < self.zap_regles.len());
                // La vignette d'abord (l'element est encore visible), la regle ensuite.
                let zone = v["zone"].as_object().and_then(|z| {
                    let lire = |k: &str| z.get(k).and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= 0.0);
                    Some((lire("x")?, lire("y")?, lire("l")?, lire("h")?))
                });
                let webview = match source {
                    Source::Onglet(id) => self.webviews.get(&id),
                    _ => None,
                };
                match (zone, webview) {
                    (Some(zone), Some(w)) if zone.2 >= 4.0 && zone.3 >= 4.0 => {
                        let cle = self.zap_capture_suivante;
                        self.zap_capture_suivante += 1;
                        self.zap_captures.insert(cle, (regle, remplace));
                        crate::moteur_ext::capturer_zone(w, self.proxy.clone(), cle, zone);
                    }
                    _ => self.poser_regle_choisie(regle, remplace, None),
                }
            }
            "zapAnnuler" => self.annuler_derniere_regle_zap(),
            // ---- panneau du zappeur : fiche d'une regle, survol, œil
            "zapModifier" => self.modifier_regle_zap(&v),
            "zapMontrer" => {
                let index = v["index"].as_u64();
                let mode = v["mode"].as_str().filter(|m| matches!(*m, "survol" | "oeil")).unwrap_or("");
                if let Some(id) = self.actif {
                    let js = match index {
                        Some(i) if !mode.is_empty() => format!("window.__trame_zap_vivant && window.__trame_zap_vivant.montrer({i}, \"{mode}\")"),
                        _ => "window.__trame_zap_vivant && window.__trame_zap_vivant.montrer(null, \"\")".to_string(),
                    };
                    self.eval_sur(Source::Onglet(id), &js);
                }
            }
            "zapRechoisir" => {
                if let Some(i) = v["index"].as_u64().filter(|i| (*i as usize) < self.zap_regles.len()) {
                    if let Some(id) = self.actif {
                        self.eval_sur(Source::Onglet(id), &format!("window.__trame_pick_remplace = {i};"));
                    }
                    self.demarrer_selecteur();
                }
            }
            "telechargementPause" | "telechargementReprendre" | "telechargementAnnuler"
            | "telechargementOuvrir" | "telechargementDossier" | "telechargementRelancer"
            | "telechargementRetirer" | "telechargementsEffacer" | "telechargementsDossier"
            | "telechargementsChoisirDossier" | "telechargementsDossierWindows"
            | "ouvrirTelechargements" => self.commande_telechargement(m, &v),
            // ---- navigation privee : bouton du pied du rail, entree du Nouvel onglet, menu de
            // la page. Ces messages doivent etre routes ICI, dans le repartiteur : ecrits dans
            // une fonction que seules les commandes de telechargement atteignent, ils partaient
            // et l'hote les ignorait EN SILENCE (constate le 2026-11-23) — les entrees ne
            // faisaient rien, et les tests d'interface, qui ne regardent que l'envoi, passaient.
            "prive" => self.ouvrir_prive(),
            "effacerCookiesSite" => self.effacer_cookies_site(v["onglet"].as_u64().map(|n| n as TabId)),
            // ---- sauvegarde automatique (meme piege, meme correction)
            "sauvegardeAuto" => {
                self.reglages.sauvegarde_auto = v["actif"]
                    .as_bool()
                    .unwrap_or(!self.reglages.sauvegarde_auto);
                self.profil.sauver_reglages(&self.reglages);
                if self.reglages.sauvegarde_auto && self.reglages.dossier_sauvegardes.trim().is_empty() {
                    self.signaler("Sauvegarde automatique : choisissez un dossier, sinon rien ne sera écrit.");
                } else {
                    info!(
                        "sauvegarde automatique : {}",
                        if self.reglages.sauvegarde_auto { "allumee" } else { "coupee" }
                    );
                }
                self.pousser_etat();
            }
            "sauvegardeAutoDossier" => match crate::systeme::choisir_dossier("Dossier des sauvegardes Trame") {
                Ok(Some(d)) => {
                    self.reglages.dossier_sauvegardes = d.clone();
                    self.profil.sauver_reglages(&self.reglages);
                    info!("sauvegarde automatique : dossier {d}");
                    self.signaler(&format!("Sauvegardes dans : {d}"));
                    self.pousser_etat();
                }
                Ok(None) => {}
                Err(e) => self.signaler(&e),
            },
            "sauvegardeAutoHeures" => {
                if let Some(h) = v["heures"].as_u64() {
                    self.reglages.sauvegarde_heures = (h as u32).clamp(1, 168);
                    self.profil.sauver_reglages(&self.reglages);
                    info!("sauvegarde automatique : toutes les {} h", self.reglages.sauvegarde_heures);
                    self.pousser_etat();
                }
            }
            "sauvegardeAutoGarder" => {
                if let Some(n) = v["garder"].as_u64() {
                    self.reglages.sauvegarde_garder = (n as u32).clamp(1, 50);
                    self.profil.sauver_reglages(&self.reglages);
                    self.pousser_etat();
                }
            }
            "sauvegardeMaintenant" => self.sauvegarder_maintenant(),
            "majVerifier" => self.verifier_maj(),
            "majInstaller" => self.installer_maj(),
            "majPlusTard" => info!("mise a jour : remise a plus tard (proposition gardee dans les reglages)"),
            "theme" => {
                let voulu = v["valeur"].as_str().unwrap_or("defaut").to_string();
                if voulu != self.reglages.theme {
                    info!("apparence : teinte {voulu}");
                    self.reglages.theme = voulu;
                    self.profil.sauver_reglages(&self.reglages);
                    self.pousser_etat();
                }
            }
            // Reglages > Apparence : style du rail replie, acces rapides et groupes d'onglets
            // choisis separement (on peut prendre le socle d'une maquette et les cartes d'une autre).
            "railStyle" => {
                let mut change = false;
                if let Some(a) = v["acces"].as_str().filter(|a| crate::model::RAIL_ACCES.contains(a)) {
                    if a != self.reglages.rail_acces {
                        self.reglages.rail_acces = a.to_string();
                        change = true;
                    }
                }
                if let Some(o) = v["onglets"].as_str().filter(|o| crate::model::RAIL_ONGLETS.contains(o)) {
                    if o != self.reglages.rail_onglets {
                        self.reglages.rail_onglets = o.to_string();
                        change = true;
                    }
                }
                if change {
                    info!("apparence : rail replie {} / {}", self.reglages.rail_acces, self.reglages.rail_onglets);
                    self.profil.sauver_reglages(&self.reglages);
                    self.pousser_etat();
                }
            }
            // Une page annonce sa couleur (script de contenu, sur changement de visibilite : seule
            // la page VISIBLE parle, donc c'est bien la teinte de l'onglet actif).
            // Valeur vide = la page n'annonce rien : la couleur d'une autre page du même onglet ne
            // doit pas rester. Gardée par onglet (voir `Onglet::couleur_page`).
            "couleur" => {
                let brute = v["valeur"].as_str().unwrap_or("").trim().to_string();
                if let (Source::Onglet(id), true) = (source, brute.is_empty() || couleur_valide(&brute)) {
                    let nouvelle = Some(brute).filter(|c| !c.is_empty());
                    let pousser = self.actif == Some(id) && self.reglages.theme == "dynamique";
                    let mut change = false;
                    if let Some(o) = self.onglet_mut(id) {
                        if o.couleur_page != nouvelle {
                            o.couleur_page = nouvelle;
                            change = true;
                        }
                    }
                    if change && pousser {
                        self.pousser_etat();
                    }
                }
            }
            "muet" => {
                if let Some(id) = v["id"].as_u64() {
                    self.basculer_muet(id as TabId);
                }
            }
            "zapOrigine" => {
                // Maintenir « voir la page d'origine » : les regles s'effacent le temps de l'appui.
                let voir = v["voir"].as_bool().unwrap_or(false);
                if let Some(id) = self.actif {
                    self.eval_sur(
                        Source::Onglet(id),
                        &format!("window.__trame_zap_vivant && window.__trame_zap_vivant.origine({voir})"),
                    );
                }
            }
            "zapCompte" => {
                // Le script vivant d'un onglet dit combien d'elements chaque regle attrape.
                // Seul le domaine de l'onglet emetteur compte : une page ne parle que d'elle.
                if let Source::Onglet(id) = source {
                    self.recevoir_compte_zap(id, &v["comptes"]);
                }
            }
            "zapAjouter" => {
                let selecteur = v["selecteur"].as_str().unwrap_or("").to_string();
                let domaine = v["domaine"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|| self.domaine_actif());
                self.ajouter_regle_zap(domaine, selecteur, "saisi".to_string(), String::new());
            }
            "zapSupprimer" => {
                if let Some(index) = v["index"].as_u64().map(|n| n as usize) {
                    if index < self.zap_regles.len() {
                        let retiree = self.zap_regles.remove(index);
                        self.profil.sauver_zap(&self.zap_regles);
                        self.effacer_apercu_zap(&retiree.apercu);
                        info!("zappeur : regle supprimee {}", retiree.selecteur);
                        self.pousser_etat();
                        if let Some(id) = self.actif {
                            self.recharger_onglet(id);
                        }
                    }
                }
            }
            "zapBasculer" => {
                if let Some(index) = v["index"].as_u64().map(|n| n as usize) {
                    if let Some(regle) = self.zap_regles.get_mut(index) {
                        self.zap_ajouts.push(RetourZap::Bascule(CleRegleZap::de(regle), regle.actif));
                        regle.actif = !regle.actif;
                        let actif = regle.actif;
                        // Couper un texte reecrit ou un repli doit rendre la page d'origine : la, il
                        // faut recharger. Sinon reappliquer suffit (pas de video relancee a zero).
                        let recharger = !actif && matches!(regle.action.as_str(), "texte" | "replier");
                        self.profil.sauver_zap(&self.zap_regles);
                        self.pousser_etat();
                        if let Some(id) = self.actif {
                            if recharger {
                                self.recharger_onglet(id);
                            } else {
                                self.appliquer_zap(id);
                            }
                        }
                        info!("zappeur : regle {} {}", index, if actif { "activee" } else { "coupee" });
                    }
                }
            }
            "zapAppliquer" => {
                if let Some(id) = self.actif {
                    self.recharger_onglet(id);
                }
            }
            "zapCopier" => {
                // Copie les regles d'un site vers un autre (« Copier vers… » du panneau).
                let de = v["de"].as_str().unwrap_or("").to_string();
                let Some(vers) = crate::model::domaine_saisi(v["vers"].as_str().unwrap_or("")) else {
                    self.signaler("Ce n'est pas un nom de site (exemple : youtube.com).");
                    return;
                };
                if de.is_empty() || de == vers {
                    return;
                }
                let n = crate::model::copier_regles_zap(&mut self.zap_regles, &de, &vers);
                if n > 0 {
                    self.profil.sauver_zap(&self.zap_regles);
                }
                info!("zappeur : {n} regle(s) copiee(s) de {de} vers {vers}");
                self.signaler(&format!("{n} règle(s) copiée(s) de {de} vers {vers}."));
                self.pousser_etat();
            }
            "zapImporter" => {
                // Regles collees sous forme de texte (export d'un autre Trame, ou de ce profil).
                let texte = v["texte"].as_str().unwrap_or("");
                if texte.len() > 400_000 {
                    self.signaler("Texte trop long pour des règles.");
                    return;
                }
                match crate::model::regles_importees(texte, &self.domaine_actif()) {
                    Ok(importees) => {
                        let mut n = 0;
                        for r in importees {
                            let doublon = self.zap_regles.iter().any(|e| {
                                e.domaine == r.domaine && e.selecteur == r.selecteur && e.texte == r.texte && e.action == r.action && e.valeur == r.valeur
                            });
                            if !doublon {
                                self.zap_regles.push(r);
                                n += 1;
                            }
                        }
                        if n > 0 {
                            self.profil.sauver_zap(&self.zap_regles);
                        }
                        info!("zappeur : {n} regle(s) importee(s)");
                        self.signaler(&format!("{n} règle(s) importée(s)."));
                        self.pousser_etat();
                        if n > 0 {
                            if let Some(id) = self.actif {
                                self.recharger_onglet(id);
                            }
                        }
                    }
                    Err(e) => self.signaler(&format!("Import impossible : {e}")),
                }
            }
            "zapPaquet" => {
                // Allume ou coupe toutes les regles d'un paquet ; s'il n'en reste aucune (toutes
                // supprimees), le paquet est remis en entier.
                let id = v["id"].as_str().unwrap_or("").to_string();
                let actif = v["actif"].as_bool().unwrap_or(true);
                let avant: Vec<(CleRegleZap, bool)> =
                    self.zap_regles.iter().filter(|r| r.paquet == id).map(|r| (CleRegleZap::de(r), r.actif)).collect();
                let mut touchees = 0;
                for r in self.zap_regles.iter_mut().filter(|r| r.paquet == id) {
                    r.actif = actif;
                    touchees += 1;
                }
                if touchees == 0 && actif {
                    if let Some(p) = crate::model::paquets_zap().into_iter().find(|p| p.id == id) {
                        touchees = p.regles.len();
                        self.zap_regles.extend(p.regles);
                    }
                }
                if touchees > 0 {
                    self.zap_ajouts.push(RetourZap::Paquet(id.clone(), avant));
                    self.profil.sauver_zap(&self.zap_regles);
                    info!("zappeur : paquet {id} {} ({touchees} regle(s))", if actif { "active" } else { "coupe" });
                    self.pousser_etat();
                    if let Some(onglet) = self.actif {
                        self.appliquer_zap(onglet);
                    }
                }
            }
            "profilDossier" => {
                let dossier = self.profil.racine().to_path_buf();
                let _ = std::process::Command::new("explorer").arg(&dossier).spawn();
                self.signaler(&format!("Profil : {}", dossier.display()));
            }
            // ---- sauvegarde et restauration du profil (voir `sauvegarde.rs`)
            "sauvegardeEnregistrer" => {
                let contenus: Vec<String> = v["contenus"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|c| c.as_str().map(str::to_string))
                            .filter(|c| crate::sauvegarde::contenu(c).is_some())
                            .collect()
                    })
                    .unwrap_or_else(crate::sauvegarde::cles_par_defaut);
                self.lancer_sauvegarde(crate::sauvegarde::Demande::Sauver {
                    // `chemin` : seulement pour les bancs d'essai (sinon le sélecteur de Windows).
                    chemin: v["chemin"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from),
                    contenus,
                    options: crate::sauvegarde::Options {
                        mot_de_passe: v["motDePasse"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                        extensions: None,
                    },
                    nom: None,
                });
            }
            // Exporter les réglages d'UNE extension Chrome dans son propre fichier (chiffré).
            // On le remet par « Restaurer », comme une sauvegarde.
            "extensionExporter" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                let mdp = v["motDePasse"].as_str().unwrap_or("").to_string();
                if id.is_empty() {
                    return;
                }
                if mdp.chars().count() < crate::coffre::LONGUEUR_MIN {
                    self.signaler(&format!("Mot de passe trop court ({} caractères au moins).", crate::coffre::LONGUEUR_MIN));
                    return;
                }
                let nom = crate::extensions_chrome::slug(&self.nom_extension_chrome(&id));
                self.lancer_sauvegarde(crate::sauvegarde::Demande::Sauver {
                    chemin: v["chemin"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from),
                    contenus: vec![crate::sauvegarde_ext::CLE_LISTE.into(), crate::sauvegarde_ext::CLE_REGLAGES.into()],
                    options: crate::sauvegarde::Options { mot_de_passe: Some(mdp), extensions: Some(vec![id]) },
                    nom: Some(format!("trame-extension-{nom}")),
                });
            }
            "sauvegardeRestaurer" => {
                self.lancer_sauvegarde(crate::sauvegarde::Demande::Restaurer {
                    chemin: v["chemin"].as_str().filter(|s| !s.is_empty()).map(PathBuf::from),
                });
            }
            "sauvegardeRestaurerConfirmer" => {
                let Some((archive, _, tous)) = self.restauration.clone() else { return };
                // À la carte : les contenus et les extensions cochés. Sans liste, tout.
                let contenus: Vec<String> = v["contenus"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).filter(|c| tous.contains(c)).collect())
                    .unwrap_or(tous);
                if contenus.is_empty() {
                    self.signaler("Rien de coché : rien à restaurer.");
                    return;
                }
                let extensions: Option<Vec<String>> = v["extensions"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect());
                // Les réglages d'extensions : déchiffrés MAINTENANT (un mauvais mot de passe se
                // dit tout de suite, Trame reste ouvert), préparés pour le démarrage suivant.
                if contenus.iter().any(|c| c == crate::sauvegarde_ext::CLE_REGLAGES) {
                    let mdp = v["motDePasse"].as_str().unwrap_or("");
                    let prepare = crate::sauvegarde::lire(&archive).and_then(|a| {
                        let bloc = a.donnees.get(crate::sauvegarde_ext::CLE_REGLAGES).cloned().unwrap_or(Value::Null);
                        crate::sauvegarde_ext::preparer(self.profil.racine(), &bloc, mdp, extensions.as_deref())
                    });
                    match prepare {
                        Ok(n) => info!("restauration : reglages de {n} extension(s) prepares"),
                        Err(e) => {
                            alerte!("restauration : reglages des extensions refuses ({e})");
                            self.signaler(&format!("Réglages des extensions : {e}."));
                            return;
                        }
                    }
                }
                match crate::sauvegarde::demander(self.profil.racine(), &archive, &contenus, extensions) {
                    Ok(()) => {
                        // On ne restaure pas sous les pieds du moteur : la commande ecrit la
                        // demande, Trame se ferme, et le demarrage suivant applique l'archive
                        // avant de lire la session. Sans cela, la sauvegarde de sortie
                        // reecrirait `session.json` par-dessus la restauration.
                        info!(
                            "restauration demandee ({} contenus) : Trame se ferme, l'archive \
                             s'appliquera au prochain demarrage",
                            contenus.len()
                        );
                        self.quitter = true;
                    }
                    Err(e) => {
                        alerte!("restauration : demande impossible ({e})");
                        self.signaler(&format!("Restauration impossible : {e}"));
                    }
                }
            }
            "sauvegardeRestaurerAnnuler" => {
                self.restauration = None;
                self.restauration_choix = None;
                self.pousser_etat();
            }
            "favorisExporterHtml" => {
                self.lancer_sauvegarde(crate::sauvegarde::Demande::ExporterFavoris {
                    chemin: None,
                    favoris: self.favoris.clone(),
                });
            }
            "favorisImporterHtml" => {
                self.lancer_sauvegarde(crate::sauvegarde::Demande::ImporterFavoris { chemin: None });
            }
            "extensionReinitialiser" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                if !id.is_empty() {
                    if let Some(racine) = self.ext_storage.as_object_mut() {
                        racine.remove(&id);
                    }
                    self.profil.sauver_ext_storage(&self.ext_storage);
                    info!("extension {id} : stockage efface");
                    self.signaler(&format!(
                        "Données de l'extension {id} effacées — rechargez la page (Ctrl+R)."
                    ));
                    self.pousser_etat();
                }
            }
            "extensionBasculer" => {
                let id = v["id"].as_str().unwrap_or("").to_string();
                let actif = v["actif"].as_bool().unwrap_or(true);
                self.basculer_extension(&id, actif);
            }
            "sceller" => {
                let fil = v["fil"]
                    .as_u64()
                    .map(|n| n as ThreadId)
                    .or_else(|| self.actif.and_then(|id| self.trouver(id)).map(|o| o.fil));
                if let Some(fil) = fil {
                    self.sceller_fil(fil);
                }
            }
            "capsuleOuvrir" => {
                if let Some(chemin) = v["chemin"].as_str() {
                    self.ouvrir_capsule(chemin);
                }
            }
            "devtools" => {
                #[cfg(debug_assertions)]
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    w.open_devtools();
                }
                #[cfg(not(debug_assertions))]
                self.signaler("Inspecteur disponible en build de developpement uniquement.");
            }
            "historiqueListe" => self.envoyer_historique(source),
            "historiqueOuvrir" => {
                let url = v["url"].as_str().unwrap_or("").to_string();
                self.ouvrir_visite(&url, v["fond"].as_bool().unwrap_or(false));
            }
            "historiqueOublier" => {
                let dates = v["dates"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                self.oublier_visites(&dates);
            }
            "historiqueVider" => {
                self.historique.clear();
                self.profil.reecrire_historique(&[]);
                self.signaler("Historique vide.");
                self.pousser_etat();
            }
            "raccourci" => {
                let action = v["action"].as_str().unwrap_or("").to_string();
                info!("raccourci recu : {action} (depuis {:?})", source);
                // Depuis la mini-fenetre, les raccourcis viseraient l'onglet actif de la fenetre
                // principale : seul Ctrl+W (fermer cet onglet) y garde un sens.
                match source {
                    Source::Onglet(id) if self.onglet_flottant() == Some(id) => {
                        if action == "fermerOnglet" {
                            self.fermer_onglet(id);
                        }
                    }
                    _ => self.raccourci(&action),
                }
            }
            "erreurUi" => {
                let message = v["message"].as_str().unwrap_or("");
                let source = v["source"].as_str().unwrap_or("");
                let ligne = v["ligne"].as_u64().unwrap_or(0);
                alerte!("erreur JavaScript dans l'interface : {message} ({source}:{ligne})");
            }
            "defilement" => {
                if let Source::Onglet(id) = source {
                    let y = v["y"].as_f64().unwrap_or(0.0);
                    if let Some(o) = self.onglet_mut(id) {
                        o.defilement = y;
                    }
                    self.lier_defilement(id, y);
                }
            }
            "coupDoeil" => {
                let url = v["url"].as_str().unwrap_or("").to_string();
                if url.starts_with("http://") || url.starts_with("https://") {
                    self.ouvrir_apercu(&url);
                }
            }
            "largeurPage" => {
                if let Source::Onglet(id) = source {
                    self.traiter_largeur_page(id, &v);
                }
            }
            "lienACote" => {
                // Lien vers un autre site, Ctrl+clic ou clic du milieu (`ui/raccourcis.js`).
                let url = v["url"].as_str().unwrap_or("").to_string();
                let premier_plan = !v["arrierePlan"].as_bool().unwrap_or(false);
                if let Source::Onglet(id) = source {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        self.ouvrir_lien_a_cote(id, url, premier_plan);
                    }
                }
            }
            "flottant" => self.traiter_ipc_flottant(source, &v),
            "apercuFermer" => self.fermer_apercu(),
            "apercuOuvrir" => {
                let url = self.apercu_url.clone();
                self.fermer_apercu();
                if !url.is_empty() {
                    info!("coup d'oeil garde comme onglet : {}", urls::affichage_court(&url));
                    let parent = self.actif;
                    self.ouvrir_onglet(url, Declencheur::Lien, parent);
                }
            }
            "clicPage" => {
                // Un clic dans l'autre page du cote a cote la rend active (barre d'adresse,
                // raccourcis), sans rien deplacer.
                if let Source::Onglet(id) = source {
                    if Some(id) != self.actif && self.dans_cote_affiche(id) {
                        self.activer(id);
                    }
                }
            }
            "extCall" => {
                let rid = v["rid"].as_str().unwrap_or("").to_string();
                let ext = v["ext"].as_str().unwrap_or("").to_string();
                let op = v["op"].as_str().unwrap_or("").to_string();
                let payload = v["payload"].clone();
                let valeur = self.extension_stockage(source, origine, &ext, &op, &payload);
                let js = format!(
                    "window.__trame_reponse && window.__trame_reponse({}, {})",
                    serde_json::to_string(&rid).unwrap_or_else(|_| "\"\"".to_string()),
                    valeur
                );
                self.eval_sur(source, &js);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::message_spontane;

    #[test]
    fn seuls_les_gestes_referment_un_menu() {
        for m in ["couleur", "defilement", "extCall", "zapCompte", "largeurPage", "pret"] {
            assert!(message_spontane(m), "{m} part sans geste");
        }
        for m in ["clicPage", "raccourci", "lienACote", "activer"] {
            assert!(!message_spontane(m), "{m} est un geste");
        }
    }
}
