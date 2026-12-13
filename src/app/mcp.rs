//! Le serveur MCP, côté application : répondre avec l'état **vivant** de Trame.
//!
//! Le fil d'écoute (`src/mcp.rs`) ne connaît ni les webviews, ni la session : il pousse un
//! `UserEvent::Mcp` et attend une réponse. Tout est donc décidé ici, sur le fil principal :
//!
//! | Outil | Ce qu'il lit |
//! |---|---|
//! | `trame_etat` | version, comptes, mémoire mesurée |
//! | `trame_fils` | les fils d'attention, avec un aperçu de leurs onglets |
//! | `trame_onglets` | les onglets, filtrables par fil |
//! | `trame_texte` | le texte d'un onglet réveillé (aller-retour avec le moteur) |
//! | `trame_lectures` | la mémoire de lecture (`lectures.jsonl`) |
//! | `trame_chercher` | la Couture : onglets, fils, puis mémoire de lecture |
//! | `trame_capsules` | les fils scellés du profil |
//!
//! Ces sept-là n'écrivent rien : leur seule conséquence est une ligne de journal.
//!
//! Les **actions** (`trame_ouvrir`, `trame_afficher`, `trame_reveiller`, `trame_endormir`,
//! `trame_sceller`) exigent en plus `mcp_actions` (« l'IA peut agir »), vérifié deux fois (fil
//! d'écoute, puis ici). Chacune affiche un message « IA : … » ; aucune ne ferme ni n'efface ;
//! `trame_ouvrir` est limité à 20 par minute et n'ouvre qu'en http(s).
//!
//! Deux exclusions, appliquées partout ici : un fil **privé** n'est jamais décrit, et un fil
//! **cloisonné** non plus, sauf si `mcp_cloisons` est allumé (une cloison existe pour être à
//! part). Un onglet interne (`trame:`) n'a pas de texte à donner : c'est l'interface.

use super::*;
use crate::carnet;
use crate::mcp::{Reponse, Requete};
use std::sync::atomic::{AtomicU64, Ordering as Atomique};
use std::sync::mpsc::Sender;

/// Numéro d'une lecture de texte en attente (jamais réutilisé : une réponse tardive ne peut pas
/// tomber sur la mauvaise demande).
static PROCHAINE_ATTENTE: AtomicU64 = AtomicU64::new(1);

/// Une lecture de texte en cours : le moteur répondra par `UserEvent::McpTexte`.
pub(super) struct AttenteTexte {
    pub(super) id: u64,
    pub(super) onglet: TabId,
    pub(super) url: String,
    pub(super) max: usize,
    pub(super) depuis: u64,
    pub(super) repondre: Sender<Reponse>,
}

impl App {
    // ------------------------------------------------------------------ branchement

    /// Démarre le serveur si les réglages le demandent. Appelé une fois, au démarrage, depuis
    /// `main.rs` : aucune surface d'interface n'existe encore, donc on ne signale rien, on
    /// journalise (le journal est la trace d'un démarrage).
    pub fn brancher_mcp(&mut self) {
        if self.reglages.mcp_actif {
            self.ouvrir_mcp();
        }
    }

    fn ouvrir_mcp(&mut self) {
        let racine = self.profil.racine().to_path_buf();
        match crate::mcp::demarrer(&racine, self.proxy.clone(), self.reglages.mcp_actions) {
            Ok(serveur) => {
                self.mcp_port = serveur.port;
                self.mcp_drapeau = Some(serveur.actif);
                self.mcp_actions_drapeau = Some(serveur.actions);
            }
            Err(e) => {
                // Un port déjà tenu ne doit pas empêcher Trame de démarrer : on le dit, on
                // éteint le réglage, et le navigateur s'ouvre normalement.
                alerte!("mcp : demarrage impossible ({e})");
                self.reglages.mcp_actif = false;
                self.profil.sauver_reglages(&self.reglages);
            }
        }
    }

    /// L'interrupteur des réglages. Allumer ouvre la porte tout de suite ; éteindre la referme
    /// (le port reste tenu jusqu'à la fermeture de Trame, mais il répond 503).
    pub(super) fn basculer_mcp(&mut self, actif: bool) {
        self.reglages.mcp_actif = actif;
        self.profil.sauver_reglages(&self.reglages);
        if !actif {
            if let Some(drapeau) = &self.mcp_drapeau {
                drapeau.store(false, Atomique::Relaxed);
            }
            self.signaler("Serveur MCP fermé : plus aucune lecture par l'IA.");
            self.pousser_etat();
            return;
        }
        match &self.mcp_drapeau {
            Some(drapeau) => drapeau.store(true, Atomique::Relaxed),
            None => self.ouvrir_mcp(),
        }
        if self.mcp_drapeau.is_some() {
            let port = self.mcp_port;
            let texte = format!("Serveur MCP ouvert : http://127.0.0.1:{port}/mcp");
            self.signaler_avec_action(&texte, "Réglages", "mcpReglages");
        } else {
            self.signaler("Serveur MCP impossible : le port est déjà tenu (voir le journal).");
        }
        self.pousser_etat();
    }

    /// Le second interrupteur, « l'IA peut agir ». Il se règle même porte fermée (il attend
    /// alors l'ouverture) et s'applique à chaud au fil d'écoute.
    pub(super) fn basculer_mcp_actions(&mut self, actif: bool) {
        self.reglages.mcp_actions = actif;
        self.profil.sauver_reglages(&self.reglages);
        if let Some(drapeau) = &self.mcp_actions_drapeau {
            drapeau.store(actif, Atomique::Relaxed);
        }
        info!("mcp : actions {}", if actif { "permises" } else { "coupees" });
        self.signaler(if actif {
            "L'IA peut désormais ouvrir, afficher, réveiller et endormir des onglets (jamais fermer)."
        } else {
            "L'IA ne peut plus agir : lecture seule."
        });
        self.pousser_etat();
    }

    /// Le jeton, pour la page des réglages (elle seule le demande ; il n'est pas dans l'état
    /// poussé à chaque changement).
    pub(super) fn jeton_mcp(&self) -> String {
        if !self.reglages.mcp_actif {
            return String::new();
        }
        crate::mcp::jeton_actuel(self.profil.racine()).unwrap_or_default()
    }

    /// Vrai quand le serveur écoute réellement (le réglage peut être allumé sans port).
    pub(super) fn mcp_ouvert(&self) -> bool {
        self.mcp_drapeau.is_some() && self.reglages.mcp_actif
    }

    // ------------------------------------------------------------------ les demandes

    /// Une demande d'outil arrive du fil d'écoute : on répond avec l'état vivant.
    pub(super) fn serviteur_mcp(&mut self, demande: Requete, repondre: Sender<Reponse>) {
        // Seconde vérification, de ce côté-ci : le fil d'écoute a pu lire l'interrupteur juste
        // avant qu'il ne se coupe. Une porte refermée l'emporte aussi.
        if demande.est_action() && !(self.reglages.mcp_actions && self.mcp_ouvert()) {
            let _ = repondre.send(Reponse::Erreur("les actions sont coupées dans Trame".into()));
            return;
        }
        if demande.est_action() {
            let reponse = self.mcp_agir(demande);
            let _ = repondre.send(reponse);
            return;
        }
        match demande {
            Requete::Etat => {
                let _ = repondre.send(Reponse::Valeur(self.mcp_etat()));
            }
            Requete::Fils => {
                let _ = repondre.send(Reponse::Valeur(self.mcp_fils()));
            }
            Requete::Onglets { fil } => {
                let _ = repondre.send(Reponse::Valeur(self.mcp_onglets(fil)));
            }
            Requete::Texte { onglet, max } => self.mcp_texte(onglet, max, repondre),
            Requete::Lectures { limite } => self.mcp_lectures(limite, repondre),
            Requete::Chercher { q, limite } => self.mcp_chercher(q, limite, repondre),
            Requete::Capsules { nom } => self.mcp_capsules(nom, repondre),
            // Déjà traitées plus haut.
            Requete::Ouvrir { .. }
            | Requete::Afficher { .. }
            | Requete::Reveiller { .. }
            | Requete::Endormir { .. }
            | Requete::Sceller { .. } => {}
        }
    }

    // ------------------------------------------------------------------ les actions

    /// Un onglet que l'IA peut toucher : il existe, son fil est lisible, ce n'est pas une page
    /// de l'interface.
    fn mcp_onglet_touchable(&self, onglet: TabId) -> Result<(), String> {
        let Some(o) = self.trouver(onglet) else {
            return Err(format!("onglet {onglet} inconnu (voir trame_onglets)"));
        };
        if !self.mcp_fil_lisible(o.fil) {
            return Err("cet onglet appartient à un fil privé ou cloisonné : l'IA n'y touche pas".into());
        }
        if o.interne() {
            return Err("page interne de Trame : l'IA n'y touche pas".into());
        }
        Ok(())
    }

    /// Chaque action se voit : un message à l'écran (« IA : … ») et une ligne de journal (écrite
    /// par le fil d'écoute). Clément sait toujours ce qui a bougé et pourquoi.
    fn mcp_agir(&mut self, demande: Requete) -> Reponse {
        match demande {
            Requete::Ouvrir { url, fil, afficher } => {
                let now = maintenant_ms();
                self.mcp_ouvertures.retain(|t| now.saturating_sub(*t) < 60_000);
                if self.mcp_ouvertures.len() >= 20 {
                    return Reponse::Erreur("trop d'ouvertures (20 par minute au plus) : réessaie plus tard".into());
                }
                // Le fil : celui demandé, sinon celui affiché ; jamais un fil privé ou cloisonné.
                // Sans fil possible, un fil « Agent IA » est créé plutôt que de laisser le tissage
                // choisir (il pourrait viser une cloison, et la page s'ouvrirait dans son profil).
                let fil = match fil {
                    Some(f) => {
                        if !self.session.fils.iter().any(|x| x.id == f) {
                            return Reponse::Erreur(format!("fil {f} inconnu (voir trame_fils)"));
                        }
                        if !self.mcp_fil_lisible(f) {
                            return Reponse::Erreur("ce fil est privé ou cloisonné : l'IA n'y ouvre rien".into());
                        }
                        f
                    }
                    None => match self.fil_affiche().filter(|f| self.mcp_fil_lisible(*f)) {
                        Some(f) => f,
                        None => {
                            let id = self.prochain_id_fil();
                            self.session.fils.push(Fil::neuf(id, "Agent IA".to_string(), now));
                            id
                        }
                    },
                };
                self.mcp_ouvertures.push(now);
                let id = self.ouvrir_onglet_mode(url.clone(), Declencheur::Saisie, None, Some(fil), afficher);
                let site = crate::urls::domaine_enregistrable(&url);
                self.signaler(&format!("IA : {site} ouvert{}", if afficher { "" } else { " en arrière-plan" }));
                Reponse::Valeur(json!({"onglet": id, "fil": fil, "url": url, "affiche": afficher}))
            }
            Requete::Afficher { onglet } => {
                if let Err(e) = self.mcp_onglet_touchable(onglet) {
                    return Reponse::Erreur(e);
                }
                self.activer(onglet);
                let titre = self.trouver(onglet).map(|o| o.libelle()).unwrap_or_default();
                self.signaler(&format!("IA : « {titre} » affiché"));
                Reponse::Valeur(json!({"onglet": onglet, "affiche": true}))
            }
            Requete::Reveiller { onglet } => {
                if let Err(e) = self.mcp_onglet_touchable(onglet) {
                    return Reponse::Erreur(e);
                }
                let deja = self.webviews.contains_key(&onglet);
                if !deja {
                    self.reveiller(onglet);
                    self.marquer_modifie();
                    self.pousser_etat();
                }
                Reponse::Valeur(json!({
                    "onglet": onglet,
                    "reveille": self.webviews.contains_key(&onglet),
                    "deja_reveille": deja,
                    "note": "la page se charge : attendre quelques secondes avant trame_texte",
                }))
            }
            Requete::Endormir { onglet } => {
                if let Err(e) = self.mcp_onglet_touchable(onglet) {
                    return Reponse::Erreur(e);
                }
                if self.trouver(onglet).map(|o| o.epingle).unwrap_or(false) {
                    return Reponse::Erreur("onglet épinglé : il ne dort jamais".into());
                }
                if !self.webviews.contains_key(&onglet) {
                    return Reponse::Valeur(json!({"onglet": onglet, "endormi": true, "deja_endormi": true}));
                }
                if !self.endormir(onglet) {
                    return Reponse::Erreur(
                        "refusé : c'est l'onglet affiché, ou il est en incrustation (Clément le regarde)".into(),
                    );
                }
                self.marquer_modifie();
                self.pousser_etat();
                Reponse::Valeur(json!({"onglet": onglet, "endormi": true}))
            }
            Requete::Sceller { fil } => {
                if !self.session.fils.iter().any(|x| x.id == fil) {
                    return Reponse::Erreur(format!("fil {fil} inconnu (voir trame_fils)"));
                }
                if !self.mcp_fil_lisible(fil) {
                    return Reponse::Erreur("ce fil est privé ou cloisonné : l'IA ne le scelle pas".into());
                }
                let avant = self.profil.lister_capsules().len();
                self.sceller_fil(fil);
                let apres = self.profil.lister_capsules();
                if apres.len() <= avant {
                    return Reponse::Erreur("capsule non écrite (fil sans page, ou écriture impossible)".into());
                }
                Reponse::Valeur(json!({"fil": fil, "scelle": true, "capsules": apres.len()}))
            }
            _ => Reponse::Erreur("pas une action".into()),
        }
    }

    /// Ce qu'un fil laisse voir : jamais un fil privé, jamais une cloison sauf réglage.
    fn mcp_fil_lisible(&self, fil: ThreadId) -> bool {
        self.session
            .fils
            .iter()
            .find(|f| f.id == fil)
            .map(|f| !f.prive && (self.reglages.mcp_cloisons || f.cloison.is_none()))
            .unwrap_or(false)
    }

    fn mcp_etat(&self) -> Value {
        let fils = self.session.fils.iter().filter(|f| self.mcp_fil_lisible(f.id)).count();
        let onglets: Vec<&Onglet> = self
            .session
            .onglets
            .iter()
            .filter(|o| self.mcp_fil_lisible(o.fil))
            .collect();
        let actif = self.actif.and_then(|id| {
            self.session
                .onglets
                .iter()
                .find(|o| o.id == id && self.mcp_fil_lisible(o.fil))
                .map(|o| json!({"id": o.id, "titre": o.libelle(), "url": o.url}))
        });
        json!({
            "application": "Trame",
            "version": env!("CARGO_PKG_VERSION"),
            "fils": fils,
            "onglets": onglets.len(),
            "onglets_reveilles": onglets.iter().filter(|o| o.eveille).count(),
            "onglet_actif": actif,
            "memoire_mo": self.derniere_mesure.mo.round(),
            "processus": self.derniere_mesure.processus,
            "memoire_disponible_mo": self.derniere_mesure.dispo_mo.round(),
            "lecture_gardee": self.reglages.memoire_lecture,
            "exclusions": {
                "prives": "jamais decrits",
                "cloisons": if self.reglages.mcp_cloisons { "descrites (reglage allume)" } else { "jamais decrites" },
            },
            "port": self.mcp_port,
        })
    }

    fn mcp_fils(&self) -> Value {
        let now = maintenant_ms();
        let fils: Vec<Value> = self
            .session
            .fils
            .iter()
            .filter(|f| self.mcp_fil_lisible(f.id))
            .map(|f| {
                let mut membres: Vec<&Onglet> = self
                    .session
                    .onglets
                    .iter()
                    .filter(|o| o.fil == f.id)
                    .collect();
                // L'aperçu : les onglets les plus vivants, c'est ce qui nomme le contexte.
                membres.sort_by(|a, b| b.vitalite.partial_cmp(&a.vitalite).unwrap_or(std::cmp::Ordering::Equal));
                let apercu: Vec<String> = membres.iter().take(4).map(|o| o.libelle()).collect();
                json!({
                    "id": f.id,
                    "nom": f.nom,
                    "onglets": membres.len(),
                    "reveilles": membres.iter().filter(|o| o.eveille).count(),
                    "a_lire": membres.iter().filter(|o| o.a_lire).count(),
                    "vitalite_max": membres.iter().map(|o| o.vitalite).fold(0.0f32, f32::max),
                    "actif_il_y_a_minutes": now.saturating_sub(f.actif_le) / 60_000,
                    "cloisonne": f.cloison.is_some(),
                    "apercu": apercu,
                })
            })
            .collect();
        let nombre = fils.len();
        json!({"fils": fils, "nombre": nombre})
    }

    fn mcp_onglets(&self, fil: Option<u32>) -> Value {
        let now = maintenant_ms();
        let onglets: Vec<Value> = self
            .session
            .onglets
            .iter()
            .filter(|o| self.mcp_fil_lisible(o.fil))
            .filter(|o| fil.map(|f| o.fil == f).unwrap_or(true))
            .map(|o| {
                json!({
                    "id": o.id,
                    "titre": o.libelle(),
                    "url": o.url,
                    "domaine": o.domaine(),
                    "fil": o.fil,
                    "vitalite": (o.vitalite * 100.0).round() / 100.0,
                    "reveille": o.eveille,
                    "a_lire": o.a_lire,
                    "epingle": o.epingle,
                    "ancre": o.ancre,
                    "position": (o.defilement * 100.0).round() / 100.0,
                    "age_minutes": now.saturating_sub(o.cree_le) / 60_000,
                    "actif_il_y_a_minutes": now.saturating_sub(o.dernier_focus.max(o.cree_le)) / 60_000,
                })
            })
            .collect();
        let nombre = onglets.len();
        json!({"onglets": onglets, "nombre": nombre})
    }

    /// Le texte d'un onglet : un aller-retour avec le moteur, donc une réponse différée.
    fn mcp_texte(&mut self, onglet: u32, max: usize, repondre: Sender<Reponse>) {
        let Some(o) = self.session.onglets.iter().find(|o| o.id == onglet) else {
            let _ = repondre.send(Reponse::Erreur(format!(
                "onglet {onglet} inconnu (voir trame_onglets)"
            )));
            return;
        };
        if !self.mcp_fil_lisible(o.fil) {
            let _ = repondre.send(Reponse::Erreur(
                "cet onglet appartient à un fil privé ou cloisonné : il n'est pas lisible".into(),
            ));
            return;
        }
        if o.interne() {
            let _ = repondre.send(Reponse::Erreur(
                "page interne de Trame (interface) : aucun texte à rendre".into(),
            ));
            return;
        }
        let url = o.url.clone();
        if !self.webviews.contains_key(&onglet) {
            let _ = repondre.send(Reponse::Erreur(format!(
                "onglet {onglet} endormi : sa page n'existe plus en mémoire, donc son texte non plus. \
                 Les pages déjà lues se trouvent dans trame_lectures."
            )));
            return;
        }
        let id = PROCHAINE_ATTENTE.fetch_add(1, Atomique::SeqCst);
        self.mcp_attente.push(AttenteTexte {
            id,
            onglet,
            url,
            max,
            depuis: maintenant_ms(),
            repondre,
        });
        let proxy = self.proxy.clone();
        if let Some(w) = self.webviews.get(&onglet) {
            let _ = w.evaluate_script_with_callback(carnet::SCRIPT_LECTURE, move |brut| {
                let _ = proxy.send_event(UserEvent::McpTexte { id, brut });
            });
        }
    }

    /// La réponse du moteur pour une lecture de texte.
    pub(super) fn mcp_texte_recu(&mut self, id: u64, brut: String) {
        let Some(position) = self.mcp_attente.iter().position(|a| a.id == id) else {
            return;
        };
        let attente = self.mcp_attente.remove(position);
        let Some(o) = self.session.onglets.iter().find(|o| o.id == attente.onglet) else {
            let _ = attente
                .repondre
                .send(Reponse::Erreur("l'onglet a été fermé pendant la lecture".into()));
            return;
        };
        // L'onglet a pu changer de page entre la demande et la réponse.
        if o.url != attente.url {
            let _ = attente.repondre.send(Reponse::Erreur(
                "l'onglet a changé de page pendant la lecture : rien n'est rendu".into(),
            ));
            return;
        }
        let valeur: Value = serde_json::from_str(&brut).unwrap_or(Value::Null);
        if valeur.is_null() {
            let _ = attente.repondre.send(Reponse::Erreur(
                "page refusée : champ de mot de passe, page vide, ou document sans texte".into(),
            ));
            return;
        }
        let titre = valeur["titre"].as_str().unwrap_or("");
        let texte = valeur["texte"].as_str().unwrap_or("");
        let total = texte.chars().count();
        let coupe: String = texte.chars().take(attente.max).collect();
        let _ = attente.repondre.send(Reponse::Valeur(json!({
            "onglet": attente.onglet,
            "titre": titre,
            "url": attente.url,
            "texte": carnet::condenser(&coupe),
            "caracteres": total,
            "tronque": total > attente.max,
        })));
    }

    /// Les attentes abandonnées (le moteur n'a jamais répondu) ne doivent pas s'accumuler.
    pub(super) fn mcp_nettoyer(&mut self) {
        let now = maintenant_ms();
        self.mcp_attente.retain(|a| now.saturating_sub(a.depuis) < 30_000);
    }

    fn mcp_lectures(&self, limite: usize, repondre: Sender<Reponse>) {
        if !self.reglages.memoire_lecture {
            let _ = repondre.send(Reponse::Erreur(
                "la mémoire de lecture est éteinte dans les réglages de Trame".into(),
            ));
            return;
        }
        let chemin = self.profil.fichier_lectures();
        let now = maintenant_ms();
        std::thread::spawn(move || {
            let lectures = carnet::lectures_recentes(&chemin, limite);
            // Un budget de texte total : une page entière, les suivantes plus courtes.
            let par_page = (40_000 / limite.max(1)).clamp(600, 12_000);
            let items: Vec<Value> = lectures
                .iter()
                .map(|l| {
                    let court: String = l.texte.chars().take(par_page).collect();
                    json!({
                        "url": l.url,
                        "titre": l.titre,
                        "quand_minutes": now.saturating_sub(l.ts) / 60_000,
                        "texte": court,
                        "tronque": l.texte.chars().count() > par_page,
                    })
                })
                .collect();
            let nombre = items.len();
            let _ = repondre.send(Reponse::Valeur(json!({
                "pages": items,
                "nombre": nombre,
                "note": if nombre == 0 { "aucune page gardee : la memoire de lecture se remplit en lisant" } else { "" },
            })));
        });
    }

    fn mcp_chercher(&self, q: String, limite: usize, repondre: Sender<Reponse>) {
        let now = maintenant_ms();
        let onglets: Vec<Onglet> = self
            .session
            .onglets
            .iter()
            .filter(|o| self.mcp_fil_lisible(o.fil))
            .cloned()
            .collect();
        let fils: Vec<Fil> = self
            .session
            .fils
            .iter()
            .filter(|f| self.mcp_fil_lisible(f.id))
            .cloned()
            .collect();
        // Ce que la Couture trouverait : onglets et fils ouverts. L'historique n'est pas
        // exposé (il contient des pages qu'aucun fil ne porte plus).
        let de_trame: Vec<Value> = search::classer(&q, &onglets, &fils, &[] as &[EntreeHistorique], now)
            .into_iter()
            .map(|r| {
                json!({
                    "genre": r.genre,
                    "titre": r.titre,
                    "detail": r.sous_titre,
                    "id": r.id,
                    "score": (r.score * 100.0).round() / 100.0,
                })
            })
            .collect();
        let chemin = self.profil.fichier_lectures();
        let memoire = self.reglages.memoire_lecture;
        std::thread::spawn(move || {
            let mut pages: Vec<Value> = Vec::new();
            if memoire {
                for t in carnet::chercher_lectures(&chemin, &q, limite, now, &|| false) {
                    pages.push(json!({
                        "url": t.url,
                        "titre": t.titre,
                        "extrait": t.extrait,
                        "quand_minutes": now.saturating_sub(t.ts) / 60_000,
                        "score": (t.score * 100.0).round() / 100.0,
                    }));
                }
            }
            let _ = repondre.send(Reponse::Valeur(json!({
                "requete": q,
                "onglets_et_fils": de_trame,
                "memoire_lecture": pages,
            })));
        });
    }

    fn mcp_capsules(&self, nom: Option<String>, repondre: Sender<Reponse>) {
        let capsules = self.profil.lister_capsules();
        let Some(nom) = nom else {
            let liste: Vec<Value> = capsules
                .iter()
                .map(|(chemin, nom)| {
                    json!({
                        "nom": nom,
                        "fichier": chemin.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                    })
                })
                .collect();
            let nombre = liste.len();
            let _ = repondre.send(Reponse::Valeur(json!({"capsules": liste, "nombre": nombre})));
            return;
        };
        // Par nom de capsule, ou par nom de fichier : les deux se devinent.
        let trouvee = capsules
            .iter()
            .find(|(chemin, nom_capsule)| {
                nom_capsule.eq_ignore_ascii_case(&nom)
                    || chemin
                        .file_stem()
                        .map(|s| s.to_string_lossy().eq_ignore_ascii_case(&nom))
                        .unwrap_or(false)
            })
            .map(|(chemin, _)| chemin.clone());
        let Some(chemin) = trouvee else {
            let _ = repondre.send(Reponse::Erreur(format!("aucune capsule nommée « {nom} »")));
            return;
        };
        let Some(capsule) = self.profil.charger_capsule(&chemin) else {
            let _ = repondre.send(Reponse::Erreur(format!("capsule « {nom} » illisible")));
            return;
        };
        let onglets: Vec<Value> = capsule
            .onglets
            .iter()
            .map(|o| {
                json!({
                    "titre": o.titre,
                    "url": o.url,
                    "a_lire": o.a_lire,
                    "vitalite": (o.vitalite * 100.0).round() / 100.0,
                })
            })
            .collect();
        let nombre = onglets.len();
        let _ = repondre.send(Reponse::Valeur(json!({
            "nom": capsule.nom,
            "cree_le": capsule.cree_le,
            "onglets": onglets,
            "nombre": nombre,
        })));
    }
}
