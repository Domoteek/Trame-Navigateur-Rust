//! Le zappeur : masquer des éléments, guetter, règles.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- zappeur

    pub(super) fn domaine_actif(&self) -> String {
        self.actif
            .and_then(|id| self.trouver(id))
            .map(|o| o.domaine())
            .unwrap_or_default()
    }

    /// CSS a appliquer sur une page : les regles de son domaine, plus les regles globales.
    pub(super) fn css_zap_pour(&self, domaine: &str) -> Option<String> {
        let mut css = String::new();
        for (i, r) in self
            .zap_regles
            .iter()
            .enumerate()
            .filter(|(_, r)| r.actif && !r.selecteur.trim().is_empty())
        {
            if r.domaine.is_empty() || r.domaine == domaine {
                let bloc = r.css_indexe(i);
                if !bloc.is_empty() {
                    css.push_str(&bloc);
                    css.push('\n');
                }
            }
        }
        if css.is_empty() {
            None
        } else {
            Some(css)
        }
    }

    /// Pose (ou remplace) la feuille de masquage dans un onglet, puis le script vivant : il
    /// cache les regles a condition de texte et compte ce que chaque regle attrape, y compris
    /// dans ce que la page charge ensuite (YouTube charge en continu).
    pub(super) fn appliquer_zap(&mut self, id: TabId) {
        let Some(onglet) = self.trouver(id) else { return };
        if !onglet.url.starts_with("http") {
            return;
        }
        let domaine = onglet.domaine();
        self.zap_comptes.remove(&id);
        let css = self.css_zap_pour(&domaine).unwrap_or_default();
        let regles: Vec<Value> = self
            .zap_regles
            .iter()
            .enumerate()
            .filter(|(_, r)| r.actif && (r.domaine.is_empty() || r.domaine == domaine))
            .filter(|(_, r)| !r.selecteur_sur().is_empty())
            .map(|(i, r)| json!({
                "i": i,
                "s": r.selecteur_sur(),
                "t": r.texte,
                "h": r.titre,
                "c": crate::model::chemin_sur(&r.chemin).unwrap_or_default(),
                "a": r.action,
                "v": if r.action == "texte" { r.valeur.as_str() } else { "" },
            }))
            .collect();
        if css.is_empty() && regles.is_empty() {
            // Plus aucune regle ici (la derniere vient d'etre coupee) : on retire ce qui a pu etre
            // pose, sans rien installer sur une page qui n'en a jamais eu.
            self.eval_sur(
                Source::Onglet(id),
                "(function(){var s=document.querySelector('style[data-trame-zap]');if(s)s.textContent='';\
                 if(window.__trame_zap_vivant){window.__trame_zap_vivant.montrer(null,'');window.__trame_zap_vivant.arreter();delete window.__trame_zap_vivant;}\
                 document.querySelectorAll('[data-trame-zap-texte]').forEach(function(e){e.removeAttribute('data-trame-zap-texte');e.style.removeProperty('display');});})();",
            );
            return;
        }
        let js = format!(
            r#"(function(){{var s=document.querySelector('style[data-trame-zap]');if(!s){{s=document.createElement('style');s.setAttribute('data-trame-zap','1');(document.head||document.documentElement).appendChild(s);}}s.textContent={css};}})();
{vivant}({regles});"#,
            css = serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".to_string()),
            vivant = crate::teinte::injecter(ZAP_VIVANT_JS, &self.palette()),
            regles = Value::Array(regles),
        );
        self.eval_sur(Source::Onglet(id), &js);
    }

    /// Ou vont les telechargements : le dossier choisi, sinon « Telechargements » de Windows,
    /// sinon (introuvable) l'ancien dossier du profil.
    pub(super) fn dossier_telechargements(&self) -> PathBuf {
        let choisi = self.reglages.dossier_telechargements.trim();
        if !choisi.is_empty() {
            return PathBuf::from(choisi);
        }
        crate::externe::dossier_telechargements_windows()
            .unwrap_or_else(|| self.profil.dossier_telechargements())
    }

    /// Un telechargement commence : il entre en tete de liste, et l'interface le montre.
    pub(super) fn telechargement_debut(&mut self, onglet: TabId, mut t: crate::telechargements::Telechargement) {
        // Le site du fichier lui-meme : celui de l'onglet a sa creation peut etre la page
        // d'accueil interne (« localhost ») ou un site quitte depuis.
        if let Ok(u) = url::Url::parse(&t.url) {
            if let Some(hote) = u.host_str() {
                t.site = hote.trim_start_matches("www.").to_string();
            }
        }
        info!("telechargement : {} -> {}", t.url, t.chemin);
        // « Ajouter à Chrome » : c'est l'installation qui parle (« Téléchargement de
        // l'extension… », puis « installée »), pas un fichier .crx au nom illisible.
        if !crate::crx::du_magasin(&t.url) {
            self.signaler(&format!("Téléchargement : {}", t.fichier));
        }
        self.telechargements.push(t.clone());
        self.profil.sauver_telechargements(&self.telechargements);
        self.pousser_etat();

        // Un onglet dont la navigation EST le telechargement n'a aucune page a montrer : il reste
        // noir, son premier chargement ne finit jamais (journal : « premier chargement sans fin »)
        // et la session le restaure au demarrage suivant, donc il RETELE charge le fichier —
        // constat de Clement le 2026-11-26 (lien de telechargement Discord : fenetre noire, puis
        // un fichier de plus a chaque demarrage).
        //
        // Le fichier, lui, survit a la fermeture de l'onglet (mesure du 2026-11-26 : 24 Mo servis
        // en 12 s, complets malgre la fermeture). Donc : si l'onglet n'a pas d'historique derriere
        // lui (ouvert POUR le fichier), on le referme ; s'il vient d'une page (la page a navigue
        // vers le fichier), on revient en arriere et la page reste.
        // Un onglet SANS titre n'a pas de document : la navigation est consommée par le
        // téléchargement. `chargement` ne suffit pas ici — la navigation différée d'un onglet neuf
        // ne le passe pas à vrai (mesuré : il valait faux au moment du téléchargement).
        let pour_le_fichier = self
            .trouver(onglet)
            .map(|o| o.titre.is_empty() && urls::meme_fichier(&o.url, &t.url))
            .unwrap_or(false);
        info!(
            "onglet {onglet} : téléchargement de {} — onglet {} ({})",
            t.url,
            self.trouver(onglet).map(|o| o.url.clone()).unwrap_or_default(),
            if pour_le_fichier { "sans page : refermer ou revenir" } else { "gardé" }
        );
        if pour_le_fichier {
            let revient = self
                .webviews
                .get(&onglet)
                .and_then(|w| w.can_go_back().ok())
                .unwrap_or(false);
            if revient {
                info!("onglet {onglet} : navigation vers un fichier — retour a la page precedente");
                if let Some(w) = self.webviews.get(&onglet) {
                    let _ = w.go_back();
                }
            } else {
                // Pas d'historique : cet onglet n'existait que pour le fichier. On le referme des
                // que des octets arrivent (`suivre_telechargements`) — le refermer tout de suite
                // annule le téléchargement.
                self.onglets_du_telechargement.insert(t.id, onglet);
            }
            self.marquer_modifie();
            self.pousser_etat();
        }
    }

    /// Referme l'onglet qui n'existait que pour un fichier, une fois que ce fichier coule.
    pub(super) fn refermer_onglet_du_telechargement(&mut self, id: u64) {
        let Some(onglet) = self.onglets_du_telechargement.remove(&id) else { return };
        if self.trouver(onglet).is_none() {
            return; // deja ferme par l'utilisateur
        }
        info!("onglet {onglet} : ouvert pour un fichier — referme (le fichier coule)");
        self.premier_chargement.remove(&onglet);
        self.fermer_onglet(onglet);
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Le moteur signale un changement d'etat (fin, echec, annulation, pause).
    pub(super) fn telechargement_etat(&mut self, id: u64, termine: bool, interrompu: bool, reprenable: bool, raison: i32, recu: u64) {
        // Avant de toucher à la liste : l'onglet qui n'existait que pour ce fichier peut partir
        // maintenant que des octets sont arrivés (ou que c'est fini).
        if recu > 0 || termine || interrompu {
            self.refermer_onglet_du_telechargement(id);
        }
        let Some(t) = self.telechargements.iter_mut().find(|t| t.id == id) else { return };
        // Deja clos : le moteur emet parfois un second evenement apres notre propre deduction
        // (voir `suivre_telechargements`). Il ne doit ni rejouer le toast, ni reinstaller un
        // paquet du Chrome Web Store, ni redater la fin.
        if termine && t.etat == "termine" {
            return;
        }
        t.recu = recu.max(t.recu);
        if termine {
            t.etat = "termine".into();
            t.fin = maintenant_ms();
            if t.total.is_none() {
                t.total = Some(t.recu);
            }
        } else if interrompu {
            // Pause demandee : l'etat reste « en pause » tant qu'on peut reprendre.
            if t.etat == "en_pause" && reprenable {
                return;
            }
            // Annulation demandee par l'utilisateur : le moteur la signale parfois avec un autre
            // motif (vu le 2026-11-22 : « le serveur a refusé ») ; elle reste une annulation.
            if t.etat == "annule" {
                return;
            }
            t.etat = if raison == 40 { "annule".into() } else { "echoue".into() };
            t.raison = crate::telechargements::raison_lisible(raison);
            t.fin = maintenant_ms();
        } else {
            if t.etat == "en_pause" {
                return;
            }
            t.etat = "en_cours".into();
        }
        let fini = !t.actif();
        let (url, chemin, nom, etat, raison_txt) = (t.url.clone(), t.chemin.clone(), t.fichier.clone(), t.etat.clone(), t.raison.clone());
        if termine {
            self.chercher_doublon(id);
        }
        if fini {
            crate::telechargements::oublier(id);
        }
        self.profil.sauver_telechargements(&self.telechargements);
        self.pousser_etat();
        match etat.as_str() {
            "termine" => {
                // Paquet du Chrome Web Store : Trame l'installe (voir `suite_telechargement`).
                self.traiter(UserEvent::Telechargement { url, chemin: Some(chemin), reussi: true });
                info!("telechargement termine : {nom}");
            }
            "echoue" => {
                // « Ajouter à Chrome » : WebView2 redirige vers `permanently-removed.invalid`,
                // qui echoue toujours. L'identifiant est dans l'adresse : on installe par lui.
                if let SuiteTelechargement::InstallerIdentifiant(_) = suite_telechargement(&url, None, false) {
                    // Cet echec est la voie normale du magasin : il ne doit pas rester dans la
                    // liste comme un telechargement « interrompu ».
                    self.telechargements.retain(|x| x.id != id);
                    self.profil.sauver_telechargements(&self.telechargements);
                    self.pousser_etat();
                    self.traiter(UserEvent::Telechargement { url, chemin: None, reussi: false });
                    return;
                }
                alerte!("telechargement echoue : {url} ({raison_txt})");
                self.signaler(&format!("Téléchargement échoué : {nom} — {raison_txt}"));
            }
            _ => {}
        }
    }

    /// La fiche produit a repondu : s'il y a plus recent, on l'annonce et on fait telecharger le
    /// nouveau programme par le gestionnaire de telechargements de Trame, pas par un second
    /// chemin qui aurait ses propres regles.
    ///
    /// L'installation elle-meme reste un geste : le setup est signe, il arrive dans le dossier
    /// de telechargements, et c'est lui qui remplace l'application.
    pub(super) fn maj(&mut self, nouveaute: Option<crate::maj::Nouveaute>) {
        let Some(nouveaute) = nouveaute else {
            info!("mise a jour : rien de plus recent que {}", crate::maj::ACTUELLE);
            return;
        };
        // Deuxieme passage (voir plus bas) : la version est deja connue, on ne reannonce rien.
        let deja = self.maj.as_ref().map(|m| m.version == nouveaute.version).unwrap_or(false);
        self.maj = Some(nouveaute.clone());
        self.pousser_etat();
        if !deja {
            info!("mise a jour : {} disponible ({})", nouveaute.version, nouveaute.url);
            self.signaler(&format!("Trame {} est disponible.", nouveaute.version));
        }
        let js = popup_maj(&nouveaute.version, crate::maj::ACTUELLE, &self.resume_maj(&nouveaute.version), &self.palette());
        match self.actif {
            Some(id) => {
                info!("mise a jour : popup pose dans l'onglet {id}");
                self.eval_sur(Source::Onglet(id), &js);
            }
            None if !deja => {
                // Au demarrage, la session restaure encore ses onglets : aucun n'est actif au
                // moment ou la fiche repond (constate le 2026-11-23). On repasse dans 4 s, SANS
                // reinterroger le reseau — la fiche nous a deja repondu.
                info!("mise a jour : aucun onglet actif, nouvelle tentative dans 4 s");
                let proxy = self.proxy.clone();
                let rappel = nouveaute.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    let _ = proxy.send_event(UserEvent::Maj(Some(rappel)));
                });
            }
            None => {
                // Toujours rien : la page des reglages reste le repli, et la proposition y vit.
                info!("mise a jour : aucun onglet actif, ouverture des reglages");
                self.ouvrir_reglages();
            }
        }
    }

    /// Relit la fiche produit (bouton « Verifier maintenant » des reglages).
    pub(super) fn verifier_maj(&mut self) {
        self.signaler("Recherche d'une mise à jour…");
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::Nouveautes(crate::nouveautes::telecharger()));
            let nouveaute = crate::maj::verifier(crate::maj::ACTUELLE);
            let _ = proxy.send_event(UserEvent::Maj(nouveaute));
        });
    }

    /// Lance le setup de la mise a jour, deja telecharge par le gestionnaire de telechargements.
    ///
    /// Le setup est un installeur Inno : c'est lui qui ferme Trame (`/CLOSEAPPLICATIONS`), parce
    /// qu'il remplace `trame.exe` — le faire fermer depuis l'interieur serait plus fragile.
    pub(super) fn installer_maj(&mut self) {
        let Some(maj) = self.maj.clone() else {
            self.signaler("Aucune mise à jour en attente.");
            return;
        };
        // On retrouve le setup par son ADRESSE, pas par son nom : Trame renomme en « (2) » pour
        // ne jamais ecraser un fichier existant.
        let deja = self
            .telechargements
            .iter()
            .find(|t| t.url == maj.url && t.etat == "termine")
            .cloned();
        let Some(telechargement) = deja else {
            // Un seul clic doit suffire — et SANS onglet : Clement ne veut ni basculer sur un
            // onglet de telechargement, ni voir une page s'ouvrir sur le lien du setup
            // (2026-11-23). Le fichier descend donc en tache de fond, directement dans le
            // dossier de telechargements, puis l'installation prend le relais : l'installeur
            // ferme Trame, et le .bat le rallume.
            let url = maj.url.clone();
            let dossier = self.dossier_telechargements();
            let nom = format!("Trame-{}-setup.exe", maj.version);
            let version = maj.version.clone();
            let proxy = self.proxy.clone();
            self.signaler("Téléchargement de la mise à jour…");
            info!("mise a jour : telechargement de {nom} en tache de fond (sans onglet)");
            std::thread::spawn(move || {
                use std::os::windows::process::CommandExt;
                let _ = std::fs::create_dir_all(&dossier);
                let cible = dossier.join(&nom);
                let ok = std::process::Command::new("curl")
                    .args([
                        "-s",
                        "-L",
                        "--max-time",
                        "900",
                        "-o",
                        cible.to_string_lossy().as_ref(),
                        &url,
                    ])
                    .creation_flags(crate::systeme::SANS_CONSOLE)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
                    && cible.exists();
                if ok {
                    info!("mise a jour : {nom} telecharge");
                    // La verification de signature se fait sur le fil principal : c'est lui qui
                    // peut refuser proprement et le DIRE a Clement.
                    let _ = proxy.send_event(UserEvent::MajTelechargee {
                        chemin: cible,
                        version,
                    });
                } else {
                    alerte!("mise a jour : telechargement de {nom} impossible");
                }
            });
            return;
        };
        if !Path::new(&telechargement.chemin).exists() {
            self.signaler("Le fichier de mise à jour a été déplacé ou supprimé.");
            return;
        }
        // Meme controle pour un fichier deja descendu par le gestionnaire de telechargements :
        // l'anciennete du fichier ne dit rien de sa signature.
        let verdict = crate::signature::verifier(Path::new(&telechargement.chemin));
        if !verdict.valide {
            alerte!(
                "mise a jour {} REFUSEE : signature absente ou invalide (code {}) — {}",
                maj.version,
                verdict.code,
                telechargement.chemin
            );
            self.signaler("Mise à jour refusée : l'installeur n'est pas signé, ou sa signature ne tient pas. Rien n'a été exécuté.");
            return;
        }
        info!("mise a jour : installation de {} ({})", maj.version, telechargement.chemin);
        lancer_installation(&telechargement.chemin);
        let lancement: Result<(), std::io::Error> = Ok(());
        match lancement {
            Ok(_) => self.signaler(&format!("Installation de Trame {} en cours…", maj.version)),
            Err(e) => {
                alerte!("mise a jour : installeur impossible a lancer ({e})");
                self.signaler("Windows n'a pas pu lancer l'installeur de mise à jour.");
            }
        }
    }

    /// Le setup d'une mise a jour est descendu : on verifie sa signature **avant** de le lancer.
    ///
    /// C'est le trou ferme en 0.4.55 : jusqu'ici la confiance reposait entierement sur « qui
    /// peut ecrire la fiche Firestore qui donne l'adresse ». Un installeur non signe, ou dont la
    /// signature ne tient pas, ne part plus — et Clement le lit a l'ecran.
    pub(super) fn maj_telechargee(&mut self, chemin: PathBuf, version: String) {
        let verdict = crate::signature::verifier(&chemin);
        if !verdict.valide {
            alerte!(
                "mise a jour {version} REFUSEE : signature absente ou invalide (code {}) — {}",
                verdict.code,
                chemin.display()
            );
            self.signaler(
                "Mise à jour refusée : l'installeur n'est pas signé, ou sa signature ne tient pas. Rien n'a été exécuté.",
            );
            self.pousser_etat();
            return;
        }
        info!("mise a jour {version} : signature valide, installation de {}", chemin.display());
        self.signaler(&format!("Mise à jour {version} vérifiée — installation en cours…"));
        lancer_installation(chemin.to_string_lossy().as_ref());
    }

    /// Chaque seconde, la progression des telechargements en cours.
    pub(super) fn suivre_telechargements(&mut self) {
        let mut change = false;
        let mut clos: Vec<(u64, u64)> = Vec::new();
        for t in self.telechargements.iter_mut().filter(|t| t.etat == "en_cours") {
            if let Some((recu, total)) = crate::telechargements::progression(t.id) {
                if recu != t.recu || (total.is_some() && total != t.total) {
                    t.recu = recu;
                    if total.is_some() {
                        t.total = total;
                    }
                    change = true;
                }
            }
            // Le moteur oublie parfois de dire qu'il a fini (WebView2 #5638) : l'operation reste
            // « en cours » alors que tous les octets sont arrives. L'interroger n'aide pas, son
            // `State` reste bloque — mais le fichier, lui, porte la taille annoncee. Cela vaut
            // preuve a lui seul. Ne pas exiger en plus `BytesReceived == total` : ce compteur se
            // fige parfois en route (constat du 2026-12-25 : 943 Ko affiches sur 2,2 Mo, fichier
            // entier sur le disque).
            if crate::telechargements::fichier_complet(&t.chemin, t.total) {
                clos.push((t.id, t.total.unwrap_or(t.recu)));
            }
        }
        if change {
            self.pousser_etat();
        }
        // Un onglet qui n'existait que pour un fichier se referme des que des octets coulent : le
        // fermer avant annulait le téléchargement (mesure du 2026-11-26), le garder laissait une
        // page noire qui se rechargeait à chaque démarrage.
        if !self.onglets_du_telechargement.is_empty() {
            let prets: Vec<u64> = self
                .onglets_du_telechargement
                .keys()
                .copied()
                .filter(|id| {
                    self.telechargements
                        .iter()
                        .any(|t| t.id == *id && (t.recu > 0 || t.etat != "en_cours"))
                })
                .collect();
            for id in prets {
                self.refermer_onglet_du_telechargement(id);
            }
        }
        for (id, recu) in clos {
            info!("telechargement {id} : fin deduite du fichier (le moteur n'a rien signale)");
            self.telechargement_etat(id, true, false, false, 0, recu);
        }
        // Le setup d'une mise a jour vient d'arriver : on enchainee sur l'installation.
        if self.maj_a_installer {
            let pret = self.maj.as_ref().and_then(|m| {
                self.telechargements
                    .iter()
                    .find(|t| t.url == m.url && t.etat == "termine")
                    .map(|t| (t.chemin.clone(), m.version.clone()))
            });
            if let Some((chemin, version)) = pret {
                self.maj_a_installer = false;
                if Path::new(&chemin).exists() {
                    info!("mise a jour : installation de {version} ({chemin})");
                    lancer_installation(&chemin);
                    self.signaler(&format!("Installation de Trame {version}…"));
                }
            }
        }
    }

    /// L'etat des telechargements pour l'interface : la liste (plus recents d'abord) et la
    /// progression d'ensemble pour l'indicateur de la barre.
    pub(super) fn telechargements_json(&self) -> Value {
        let actifs: Vec<&crate::telechargements::Telechargement> =
            self.telechargements.iter().filter(|t| t.actif()).collect();
        let (recu, total): (u64, u64) = actifs
            .iter()
            .filter_map(|t| t.total.map(|tot| (t.recu, tot)))
            .fold((0, 0), |(r, s), (a, b)| (r + a, s + b));
        let progression = if total > 0 { Some(recu as f64 / total as f64) } else { None };
        let liste: Vec<Value> = self
            .telechargements
            .iter()
            .rev()
            .take(150)
            .map(|t| {
                let existe = t.etat != "termine" || Path::new(&t.chemin).exists();
                json!({
                    "id": t.id,
                    "url": t.url,
                    "fichier": t.fichier,
                    "chemin": t.chemin,
                    "site": t.site,
                    "total": t.total,
                    "recu": t.recu,
                    "recuLisible": crate::telechargements::taille_lisible(t.recu),
                    "totalLisible": t.total.map(crate::telechargements::taille_lisible),
                    "etat": t.etat,
                    "raison": t.raison,
                    "debut": t.debut,
                    "fin": t.fin,
                    // Un fichier termine puis deplace ou supprime : on le dit.
                    "existe": existe,
                    // Range dans un sous-dossier (`rangement.rs`) : ou, et pourquoi.
                    "range": t.range,
                    "rangeRaison": t.range_raison,
                })
            })
            .collect();
        json!({
            "liste": liste,
            "actifs": actifs.len(),
            "progression": progression,
            "dossier": self.dossier_dl.borrow().display().to_string(),
            "rangement": self.reglages.rangement.actif,
            "dernierTermine": self.telechargements.iter().rev().find(|t| t.etat == "termine").map(|t| t.fin).unwrap_or(0),
        })
    }

    /// Commandes de la page « Téléchargements » et de l'indicateur de la barre.
    pub(super) fn commande_telechargement(&mut self, m: &str, v: &Value) {
        info!("telechargements : commande {m}");
        let id = v["id"].as_u64().unwrap_or(0);
        let trouve = self.telechargements.iter().find(|t| t.id == id).cloned();
        match m {
            "telechargementPause" | "telechargementReprendre" | "telechargementAnnuler" => {
                let Some(t) = trouve else { return };
                let ordre = match m {
                    "telechargementPause" => "pause",
                    "telechargementReprendre" => "reprendre",
                    _ => "annuler",
                };
                if !crate::telechargements::commander(id, ordre) {
                    // Le moteur n'a plus la main dessus. La liste doit suivre, sinon l'entree reste
                    // « en cours » pour toujours : ni annulable, ni retirable.
                    if crate::telechargements::fichier_complet(&t.chemin, t.total) {
                        let recu = t.total.unwrap_or(t.recu);
                        self.telechargement_etat(id, true, false, false, 0, recu);
                        return;
                    }
                    if ordre != "annuler" {
                        self.signaler("Ce téléchargement n'est plus en cours.");
                        return;
                    }
                    info!("telechargement {} : le moteur refuse l'annulation, entree close", t.fichier);
                    crate::telechargements::oublier(id);
                }
                if let Some(e) = self.telechargements.iter_mut().find(|e| e.id == id) {
                    match ordre {
                        "pause" => e.etat = "en_pause".into(),
                        "reprendre" => e.etat = "en_cours".into(),
                        _ => {
                            e.etat = "annule".into();
                            e.raison = crate::telechargements::raison_lisible(40);
                            e.fin = maintenant_ms();
                        }
                    }
                }
                info!("telechargement {} : {ordre}", t.fichier);
                self.profil.sauver_telechargements(&self.telechargements);
                self.pousser_etat();
            }
            "telechargementOuvrir" => {
                let Some(t) = trouve else { return };
                if !Path::new(&t.chemin).exists() {
                    self.signaler("Ce fichier a été déplacé ou supprimé.");
                } else if !crate::externe::ouvrir_uri(&t.chemin) {
                    self.signaler("Windows n'a pas pu ouvrir ce fichier.");
                }
            }
            "telechargementDossier" => {
                let Some(t) = trouve else { return };
                let chemin = Path::new(&t.chemin).to_path_buf();
                if chemin.exists() {
                    info!("telechargements : {} montre dans son dossier ({})", t.fichier, chemin.display());
                    if !crate::externe::montrer_dans_dossier(&chemin) {
                        self.signaler("Windows n'a pas pu ouvrir l'Explorateur.");
                    }
                } else {
                    // Le fichier a bouge ou disparu : on ouvre le dossier ou il devait etre. Et
                    // jamais par `explorer.exe` : sur un chemin invalide il n'echoue pas, il
                    // ouvre son dossier par defaut (« Documents ») et on croit s'etre trompe.
                    let dossier = chemin.parent().map(Path::to_path_buf).unwrap_or_else(|| self.dossier_dl.borrow().clone());
                    if !crate::externe::ouvrir_dossier(&dossier) {
                        self.signaler(&format!("Ce dossier est introuvable : {}", dossier.display()));
                    }
                }
            }
            "telechargementRelancer" => {
                let Some(t) = trouve else { return };
                // Le meme lien, dans un onglet : le moteur relance le telechargement.
                self.ouvrir_onglet(t.url.clone(), Declencheur::Lien, None);
            }
            "telechargementRetirer" => {
                self.telechargements.retain(|t| t.id != id || t.actif());
                self.profil.sauver_telechargements(&self.telechargements);
                self.pousser_etat();
            }
            "telechargementsEffacer" => {
                let avant = self.telechargements.len();
                self.telechargements.retain(|t| t.actif());
                info!("telechargements : liste videe ({} entree(s))", avant - self.telechargements.len());
                self.profil.sauver_telechargements(&self.telechargements);
                self.pousser_etat();
            }
            "telechargementsDossier" => {
                // Le dossier est relu au moment du clic : s'il a change depuis le demarrage,
                // c'est le nouveau qui compte, pas une valeur gardee en memoire.
                let dossier = self.dossier_telechargements();
                *self.dossier_dl.borrow_mut() = dossier.clone();
                let _ = std::fs::create_dir_all(&dossier);
                info!("telechargements : dossier ouvert ({})", dossier.display());
                if !crate::externe::ouvrir_dossier(&dossier) {
                    self.signaler(&format!("Windows n'a pas pu ouvrir ce dossier : {}", dossier.display()));
                }
            }
            "telechargementsChoisirDossier" => match crate::systeme::choisir_dossier("Dossier des téléchargements") {
                Ok(Some(d)) => {
                    self.reglages.dossier_telechargements = d.clone();
                    self.profil.sauver_reglages(&self.reglages);
                    *self.dossier_dl.borrow_mut() = PathBuf::from(&d);
                    info!("telechargements : dossier {d}");
                    self.signaler(&format!("Téléchargements : {d}"));
                    self.pousser_etat();
                }
                Ok(None) => {}
                Err(e) => self.signaler(&e),
            },
            "telechargementsDossierWindows" => {
                self.reglages.dossier_telechargements.clear();
                self.profil.sauver_reglages(&self.reglages);
                *self.dossier_dl.borrow_mut() = self.dossier_telechargements();
                self.pousser_etat();
            }
            "ouvrirTelechargements" => self.ouvrir_page_interne(PAGE_TELECHARGEMENTS),
            _ => {}
        }
    }

    /// Releve, chaque seconde, quels onglets jouent du son. Le rail n'est repousse que si la liste
    /// change (une page qui joue en continu ne coute rien de plus).
    pub(super) fn suivre_le_son(&mut self) {
        let maintenant: std::collections::HashSet<TabId> = self
            .webviews
            .iter()
            .filter(|(_, w)| crate::moteur_ext::son_en_cours(w))
            .map(|(id, _)| *id)
            .collect();
        // Un onglet ferme n'a plus a etre muet.
        let ouverts: std::collections::HashSet<TabId> = self.session.onglets.iter().map(|o| o.id).collect();
        self.muets.retain(|id| ouverts.contains(id));
        if maintenant != self.sonores {
            self.sonores = maintenant;
            self.pousser_etat();
        }
    }

    /// Coupe ou rend le son d'un onglet (clic sur son haut-parleur dans le rail).
    pub(super) fn basculer_muet(&mut self, id: TabId) {
        let muet = !self.muets.contains(&id);
        if muet {
            self.muets.insert(id);
        } else {
            self.muets.remove(&id);
        }
        if let Some(w) = self.webviews.get(&id) {
            crate::moteur_ext::regler_muet(w, muet);
        }
        info!("onglet {id} : son {}", if muet { "coupe" } else { "rendu" });
        self.pousser_etat();
    }

    /// Comptes remontes par le script vivant d'un onglet. Met a jour « vu le » des regles qui
    /// attrapent quelque chose (ecrit au plus une fois par heure et par regle, pour ne pas
    /// reecrire zap.json a chaque defilement).
    pub(super) fn recevoir_compte_zap(&mut self, id: TabId, comptes: &Value) {
        let Some(domaine) = self.trouver(id).map(|o| o.domaine()) else { return };
        let Some(liste) = comptes.as_array() else { return };
        let maintenant = maintenant_ms();
        let mut releves = Vec::new();
        let mut a_sauver = false;
        for c in liste.iter().take(500) {
            let (Some(i), Some(n)) = (c["i"].as_u64(), c["n"].as_u64()) else { continue };
            let i = i as usize;
            // Seules les regles qui s'appliquent vraiment a ce domaine sont acceptees.
            let Some(regle) = self.zap_regles.get_mut(i) else { continue };
            if !(regle.domaine.is_empty() || regle.domaine == domaine) {
                continue;
            }
            let n = n.min(100_000) as u32;
            if n > 0 && maintenant.saturating_sub(regle.vu_le) > 3_600_000 {
                regle.vu_le = maintenant;
                a_sauver = true;
            }
            releves.push((i, n));
        }
        self.zap_comptes.insert(id, releves);
        if a_sauver {
            self.profil.sauver_zap(&self.zap_regles);
        }
        if self.actif == Some(id) && self.zap_ouvert {
            self.pousser_etat();
        }
    }

    pub(super) fn ajouter_regle_zap(&mut self, domaine: String, selecteur: String, libelle: String, texte: String) {
        self.ajouter_regle_zap_action(domaine, selecteur, libelle, texte, String::new(), String::new());
    }

    /// Bouton « Annuler la dernière » : defait le dernier changement de la session — une regle
    /// ajoutee, une regle coupee ou rallumee, un prereglage coupe ou allume. Avant la 0.4.122, il ne
    /// defaisait qu'un ajout : Clement avait coupe une regle par megarde et ne savait pas la
    /// remettre (2026-12-08).
    pub(super) fn annuler_derniere_regle_zap(&mut self) {
        let position = |regles: &[RegleZap], cle: &CleRegleZap| regles.iter().rposition(|r| CleRegleZap::de(r) == *cle);
        let mut recharger = false;
        let message = loop {
            let Some(retour) = self.zap_ajouts.pop() else {
                self.signaler("Rien à annuler.");
                return;
            };
            match retour {
                RetourZap::Ajout(cle) => {
                    if let Some(i) = position(&self.zap_regles, &cle) {
                        let retiree = self.zap_regles.remove(i);
                        self.effacer_apercu_zap(&retiree.apercu);
                        recharger = matches!(retiree.action.as_str(), "texte" | "replier");
                        break format!("Ajout annulé : {}", retiree.libelle);
                    }
                }
                RetourZap::Bascule(cle, etait) => {
                    if let Some(i) = position(&self.zap_regles, &cle) {
                        let r = &mut self.zap_regles[i];
                        recharger = !etait && matches!(r.action.as_str(), "texte" | "replier");
                        r.actif = etait;
                        break format!("{} : {}", if etait { "Règle rallumée" } else { "Règle recoupée" }, r.libelle);
                    }
                }
                RetourZap::Paquet(id, etats) => {
                    let mut n = 0;
                    // Le prereglage n'avait plus de regle : il vient d'etre reinstalle, on le retire.
                    if etats.is_empty() {
                        let avant = self.zap_regles.len();
                        self.zap_regles.retain(|r| r.paquet != id);
                        n = avant - self.zap_regles.len();
                    }
                    for (cle, etait) in etats {
                        if let Some(i) = position(&self.zap_regles, &cle) {
                            self.zap_regles[i].actif = etait;
                            n += 1;
                        }
                    }
                    if n > 0 {
                        let titre = crate::model::paquets_zap().into_iter().find(|p| p.id == id).map(|p| p.titre).unwrap_or("préréglage");
                        break format!("Préréglage remis comme avant : {titre}");
                    }
                }
            }
            // La regle visee n'existe plus (supprimee entre-temps) : on passe au retour precedent.
        };
        self.profil.sauver_zap(&self.zap_regles);
        info!("zappeur : annulation ({message})");
        self.signaler(&message);
        self.pousser_etat();
        if let Some(id) = self.actif {
            if recharger {
                self.recharger_onglet(id);
            } else {
                self.appliquer_zap(id);
            }
        }
    }

    pub(super) fn ajouter_regle_zap_action(
        &mut self,
        domaine: String,
        selecteur: String,
        libelle: String,
        texte: String,
        action: String,
        valeur: String,
    ) {
        let selecteur = selecteur.trim().to_string();
        if selecteur.is_empty() {
            return;
        }
        self.inserer_regle_zap(RegleZap {
            texte,
            action,
            valeur,
            ..RegleZap::nouvelle(&domaine, &selecteur, &libelle)
        });
    }

    /// Ajoute une regle (sans doublon), l'applique a l'onglet affiche et le dit.
    pub(super) fn inserer_regle_zap(&mut self, regle: RegleZap) {
        if self.zap_regles.iter().any(|r| {
            r.domaine == regle.domaine
                && r.selecteur == regle.selecteur
                && r.texte == regle.texte
                && r.titre == regle.titre
                && r.action == regle.action
                && r.valeur == regle.valeur
        }) {
            self.effacer_apercu_zap(&regle.apercu);
            self.signaler("Cette règle existe déjà.");
            return;
        }
        let (domaine, libelle) = (regle.domaine.clone(), regle.libelle.clone());
        self.zap_ajouts.push(RetourZap::Ajout(CleRegleZap::de(&regle)));
        self.zap_regles.push(regle);
        self.profil.sauver_zap(&self.zap_regles);
        let etiquette = if domaine.is_empty() {
            "tous les sites".to_string()
        } else {
            domaine
        };
        let selecteur = self.zap_regles.last().map(|r| r.selecteur.clone()).unwrap_or_default();
        info!("zappeur : regle ajoutee ({etiquette}) {selecteur}");
        let nom = self.zap_regles.last().map(|r| r.nom_action()).unwrap_or("masqué");
        let mut lettres = nom.chars();
        let nom_maj: String = lettres.next().map(|c| c.to_uppercase().chain(lettres).collect()).unwrap_or_default();
        let quoi = if libelle.is_empty() { selecteur } else { libelle };
        self.signaler(&format!("{nom_maj} sur {etiquette} : {quoi}"));
        if let Some(id) = self.actif {
            self.appliquer_zap(id);
        }
        self.pousser_etat();
    }

    /// La vignette d'un choix est arrivee (ou la capture a echoue) : on pose la regle.
    pub(super) fn zap_apercu_recu(&mut self, cle: u64, octets: Option<Vec<u8>>) {
        if let Some((regle, remplace)) = self.zap_captures.remove(&cle) {
            self.poser_regle_choisie(regle, remplace, octets);
        }
        // La fin du choix attendait cette capture (voir `fin_choix_zap`).
        if self.zap_captures.is_empty() && self.choix_zap_fini {
            self.choix_zap_fini = false;
            self.fin_choix_zap();
        }
    }

    /// Ecrit une vignette dans `zap-apercus/` du profil et rend son nom de fichier.
    pub(super) fn ecrire_apercu_zap(&self, octets: &[u8]) -> Option<String> {
        let dossier = self.profil.racine().join("zap-apercus");
        std::fs::create_dir_all(&dossier).ok()?;
        let nom = format!("{}-{}.jpg", maintenant_ms(), self.zap_capture_suivante);
        match std::fs::write(dossier.join(&nom), octets) {
            Ok(()) => Some(nom),
            Err(e) => {
                alerte!("zappeur : vignette non ecrite ({e})");
                None
            }
        }
    }

    /// Retire la vignette d'une regle (supprimee, ou remplacee par une nouvelle).
    pub(super) fn effacer_apercu_zap(&self, nom: &str) {
        if !nom.is_empty() && nom.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
            let _ = std::fs::remove_file(self.profil.racine().join("zap-apercus").join(nom));
        }
    }

    /// Pose la regle choisie dans la page : nouvelle, ou a la place de la regle `remplace`
    /// (« Rechoisir l'élément » de la fiche). Un rechoix change ce qui est vise (repere, nom,
    /// vignette) et garde ce qui a ete regle dans la fiche : action, page, site.
    pub(super) fn poser_regle_choisie(&mut self, mut regle: RegleZap, remplace: Option<usize>, octets: Option<Vec<u8>>) {
        if let Some(o) = octets.as_deref() {
            if let Some(nom) = self.ecrire_apercu_zap(o) {
                regle.apercu = nom;
            }
        }
        let Some(i) = remplace.filter(|i| *i < self.zap_regles.len()) else {
            self.inserer_regle_zap(regle);
            return;
        };
        let ancienne = self.zap_regles[i].apercu.clone();
        let r = &mut self.zap_regles[i];
        r.selecteur = regle.selecteur;
        r.titre = regle.titre;
        r.texte = regle.texte;
        r.libelle = regle.libelle;
        r.apercu = regle.apercu;
        r.vu_le = 0;
        r.actif = true;
        let nom = r.libelle.clone();
        if ancienne != self.zap_regles[i].apercu {
            self.effacer_apercu_zap(&ancienne);
        }
        self.profil.sauver_zap(&self.zap_regles);
        info!("zappeur : regle {i} rechoisie ({nom})");
        self.signaler(&format!("Règle mise à jour : {nom}"));
        if let Some(id) = self.actif {
            self.appliquer_zap(id);
        }
        self.pousser_etat();
    }

    /// Fiche d'une regle (panneau du zappeur) : nom, ou elle vaut (cette page, ce site, partout),
    /// ce qu'elle fait, et pour les curieux son selecteur. Chaque champ est controle comme a
    /// l'import (`regles_importees`).
    pub(super) fn modifier_regle_zap(&mut self, v: &Value) {
        let Some(i) = v["index"].as_u64().map(|n| n as usize).filter(|i| *i < self.zap_regles.len()) else {
            return;
        };
        let domaine_actif = self.domaine_actif();
        let r = &mut self.zap_regles[i];
        let mut change = false;
        if let Some(nom) = v["libelle"].as_str() {
            let nom: String = nom.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(80).collect();
            if !nom.is_empty() && nom != r.libelle {
                r.libelle = nom;
                change = true;
            }
        }
        // Portee : « page » (le chemin donne), « site » (le domaine de la regle, ou celui de la
        // page ouverte pour une regle « partout »), « partout ».
        match v["portee"].as_str() {
            Some("page") => {
                if let Some(c) = v["chemin"].as_str().and_then(crate::model::chemin_sur) {
                    if r.domaine.is_empty() {
                        r.domaine = domaine_actif.clone();
                    }
                    r.chemin = c;
                    change = true;
                }
            }
            Some("site") => {
                if r.domaine.is_empty() && !domaine_actif.is_empty() {
                    r.domaine = domaine_actif.clone();
                }
                r.chemin.clear();
                change = true;
            }
            Some("partout") => {
                r.domaine.clear();
                r.chemin.clear();
                change = true;
            }
            _ => {}
        }
        let mut refus = None;
        if let Some(action) = v["action"].as_str() {
            // Les actions qui demandent une valeur (texte, style) ne se choisissent pas ici.
            if matches!(action, "" | "elargir" | "replier" | "garder" | "haut" | "bas") && action != r.action {
                if action == "garder" && r.selecteur.contains(":has(") {
                    refus = Some("« Garder seul » ne marche pas avec ce repère : rechoisissez l'élément.");
                } else {
                    r.action = action.to_string();
                    r.valeur.clear();
                    change = true;
                }
            }
        }
        if let Some(sel) = v["selecteur"].as_str() {
            let sel: String = sel.chars().filter(|c| !c.is_control()).take(400).collect::<String>().trim().to_string();
            if !sel.is_empty() && sel != r.selecteur {
                r.selecteur = sel;
                r.titre.clear();
                r.vu_le = 0;
                change = true;
            }
        }
        if let Some(actif) = v["actif"].as_bool() {
            if actif != r.actif {
                r.actif = actif;
                change = true;
            }
        }
        if let Some(message) = refus {
            self.signaler(message);
        }
        if !change {
            return;
        }
        self.profil.sauver_zap(&self.zap_regles);
        info!("zappeur : regle {i} modifiee depuis sa fiche");
        if let Some(id) = self.actif {
            self.appliquer_zap(id);
        }
        self.pousser_etat();
    }

    pub(super) fn basculer_zap(&mut self) {
        // Si le panneau montre une extension, un clic le referme et le remet en mode zappeur.
        if self.zap_ouvert && (self.panneau_extension.is_some() || self.volet_favoris) {
            self.fermer_panneau_droit();
            return;
        }
        self.zap_ouvert = !self.zap_ouvert;
        // Le panneau a servi a une extension : il en montre encore la fenetre. Le recharger sur
        // les regles laissait voir l'extension le temps du chargement (« masquer la publicite me
        // fait voir les extensions », 2026-11-22). On repart d'un panneau neuf, dans le profil
        // principal, qui ne montre que les regles.
        if self.zap_ouvert && (self.zap_montre_extension || self.zap_profil.is_some()) {
            if let Some(w) = &self.zap {
                let _ = w.set_visible(false);
            }
            self.zap = None;
            self.zap_profil = None;
            self.zap_montre_extension = false;
        }
        if self.zap_ouvert && self.zap.is_none() {
            let panneau = self.creer_vue_zap(None, None);
            self.zap = panneau;
        }
        if self.zap_ouvert {
            self.panneau_extension = None;
            self.popup_taille = None;
        }
        self.appliquer_geometrie();
        if let Some(w) = &self.zap {
            let _ = w.set_visible(self.zap_ouvert);
            if self.zap_ouvert {
                let _ = w.focus();
            }
        }
        self.pousser_etat();
    }

    /// Le volet « Favoris » dans le panneau de droite (clic droit sur l'étoile, Ctrl+Maj+O) :
    /// `ouvert` impose l'état, `None` bascule. Il prend la place du volet Masquer ou d'une
    /// extension ; le volet Masquer, rouvert ensuite, repart d'un panneau neuf.
    pub(super) fn volet_favoris(&mut self, ouvert: Option<bool>) {
        let ouvrir = ouvert.unwrap_or(!(self.zap_ouvert && self.volet_favoris));
        if !ouvrir {
            if self.volet_favoris {
                self.fermer_panneau_droit();
            }
            return;
        }
        if self.zap_ouvert && self.volet_favoris {
            if let Some(w) = &self.zap {
                let _ = w.focus();
            }
            return;
        }
        if let Err(e) = self.naviguer_panneau("trame://localhost/favoris.html", None) {
            alerte!("volet des favoris : {e}");
            self.signaler("Impossible d'ouvrir le volet des favoris.");
            return;
        }
        self.panneau_extension = None;
        self.zap_montre_extension = true; // le volet Masquer repartira d'un panneau neuf
        self.popup_taille = None;
        self.volet_favoris = true;
        self.zap_ouvert = true;
        self.appliquer_geometrie();
        if let Some(w) = &self.zap {
            let _ = w.set_visible(true);
            let _ = w.focus();
        }
        info!("panneau droit : volet des favoris");
        self.pousser_etat();
    }

    pub(super) fn fermer_panneau_droit(&mut self) {
        self.zap_ouvert = false;
        self.volet_favoris = false;
        let ancien = self.panneau_extension.take();
        if let Some(id) = ancien {
            info!("panneau droit ferme (extension {id})");
        }
        self.appliquer_geometrie();
        if let Some(w) = &self.zap {
            let _ = w.set_visible(false);
        }
        self.pousser_etat();
    }
}
