//! Types du domaine : onglets, fils, capsules, session, extensions.
//!
//! Tout ce qui doit survivre a un redemarrage est `Serialize`/`Deserialize`.
//! L'etat de rendu (webview vivante, chargement en cours) est `#[serde(skip)]` :
//! c'est un fait d'execution, pas un fait de profil.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub type TabId = u32;
pub type ThreadId = u32;

/// D'ou vient un onglet. C'est la matiere premiere de la provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Declencheur {
    /// Lien clique dans un onglet existant (le parent est connu).
    Lien,
    /// Saisie dans la Couture.
    Saisie,
    /// Nouvel onglet vide.
    NouvelOnglet,
    /// Restaure d'une session precedente.
    Restauration,
    /// Ouvert depuis une capsule.
    Capsule,
    /// Rouvert apres fermeture (Ctrl+Maj+T).
    Reouverture,
}

impl Declencheur {
    pub fn libelle(self) -> &'static str {
        match self {
            Declencheur::Lien => "lien",
            Declencheur::Saisie => "saisie",
            Declencheur::NouvelOnglet => "nouvel onglet",
            Declencheur::Restauration => "restauration",
            Declencheur::Capsule => "capsule",
            Declencheur::Reouverture => "reouverture",
        }
    }
}

fn vitalite_par_defaut() -> f32 {
    0.70
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Onglet {
    pub id: TabId,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub titre: String,
    #[serde(default)]
    pub favicon: Option<String>,
    pub fil: ThreadId,
    #[serde(default)]
    pub parent: Option<TabId>,
    #[serde(default = "declencheur_defaut")]
    pub declencheur: Declencheur,
    pub cree_le: u64,
    #[serde(default)]
    pub dernier_focus: u64,
    #[serde(default)]
    pub nb_focus: u32,
    #[serde(default)]
    pub temps_actif_ms: u64,
    #[serde(default)]
    pub defilement: f64,
    /// Ancrage : echappe a la decroissance et a la veille.
    #[serde(default)]
    pub ancre: bool,
    /// Épinglé (2026-12-12, variante 1A de docs/maquettes/epingles-favoris.html) : une tuile en
    /// haut du rail, hors des fils ; ne s'endort pas, ne se met pas en pause, n'est fermé ni par
    /// Ctrl+W, ni par « fermer le fil », ni par « fermer les autres ».
    #[serde(default)]
    pub epingle: bool,
    /// Mis de cote pour lecture ulterieure : la decroissance est ralentie.
    #[serde(default)]
    pub a_lire: bool,
    #[serde(default = "vitalite_par_defaut")]
    pub vitalite: f32,
    /// Etat d'execution : une webview vit-elle pour cet onglet ?
    #[serde(skip)]
    pub eveille: bool,
    #[serde(skip)]
    pub chargement: bool,
    /// Rendez-vous : l'onglet est mis de cote (cache du rail, en veille) jusqu'a cette heure
    /// (ms), ou il revient de lui-meme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendez_vous: Option<u64>,
    /// Fermeture programmee (ms) : l'onglet se ferme seul a cette heure (il reste rouvrable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fermeture: Option<u64>,
    /// Revenu d'un rendez-vous et pas encore regarde.
    #[serde(skip)]
    pub revenu: bool,
    /// Teinte dynamique : couleur annoncée par la page (`<meta name="theme-color">`), relue à
    /// chaque fois que la page devient visible ; None quand elle n'en annonce pas. Gardée PAR
    /// ONGLET : avant, une seule valeur suivait la dernière page qui en annonçait une, et un
    /// site sans couleur gardait celle du site d'avant.
    #[serde(skip)]
    pub couleur_page: Option<String>,
    /// Teinte dynamique : couleur dominante de l'icône du site (`teinte::couleur_dominante`),
    /// gardée pour qu'un onglet restauré en veille ait déjà sa teinte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub couleur_icone: Option<String>,
    /// L'adresse de l'icône dont `couleur_icone` a été tirée, confirmée par deux lectures : une
    /// couleur ne vaut que pour CETTE icône. 0.4.137 (sans ce champ) et 0.4.138 (champ nommé
    /// `couleur_icone_de`, lu trop tôt) ont enregistré des couleurs fausses — un même rouge sur
    /// viainvest, Anime-Sama, Réglages… chez Clément le 2026-12-12 : sans `couleur_icone_source`,
    /// la couleur est ignorée et relue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub couleur_icone_source: Option<String>,
}

fn declencheur_defaut() -> Declencheur {
    Declencheur::Saisie
}

impl Onglet {
    pub fn neuf(id: TabId, url: String, fil: ThreadId, declencheur: Declencheur, now: u64) -> Self {
        Onglet {
            id,
            url,
            titre: String::new(),
            favicon: None,
            fil,
            parent: None,
            declencheur,
            cree_le: now,
            dernier_focus: now,
            nb_focus: 1,
            temps_actif_ms: 0,
            defilement: 0.0,
            ancre: false,
            epingle: false,
            a_lire: false,
            vitalite: vitalite_par_defaut(),
            eveille: false,
            chargement: false,
            rendez_vous: None,
            fermeture: None,
            revenu: false,
            couleur_page: None,
            couleur_icone: None,
            couleur_icone_source: None,
        }
    }

    pub fn domaine(&self) -> String {
        crate::urls::domaine_enregistrable(&self.url)
    }

    /// Ancré ou épinglé : échappe à la décroissance de vitalité et à la veille.
    pub fn protege(&self) -> bool {
        self.ancre || self.epingle
    }

    /// La couleur de l'icône, si elle a été tirée de l'icône que l'onglet montre maintenant.
    pub fn couleur_icone_valable(&self) -> Option<String> {
        match (&self.couleur_icone, &self.couleur_icone_source, &self.favicon) {
            (Some(c), Some(de), Some(f)) if de == f => Some(c.clone()),
            _ => None,
        }
    }

    pub fn interne(&self) -> bool {
        self.url.starts_with("trame:")
    }

    /// Libelle affiche : le titre, sinon le nom de la page interne, sinon l'URL courte.
    pub fn libelle(&self) -> String {
        if !self.titre.trim().is_empty() {
            return self.titre.clone();
        }
        if let Some(nom) = crate::urls::nom_page_interne(&self.url) {
            return nom.to_string();
        }
        if self.interne() {
            return "Page interne".to_string();
        }
        crate::urls::affichage_court(&self.url)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fil {
    pub id: ThreadId,
    #[serde(default)]
    pub nom: String,
    /// `true` tant que le nom est genere : il sera remplace a la premiere occasion.
    #[serde(default)]
    pub auto_nom: bool,
    pub cree_le: u64,
    #[serde(default)]
    pub actif_le: u64,
    #[serde(default)]
    pub replie: bool,
    /// Fil cloisonne : ses onglets vivent dans leur propre profil WebView2 — connexions,
    /// cookies et extensions a part. `None` : le profil principal, comme tous les autres fils.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloison: Option<Cloison>,
    /// Fil de navigation privee : profil WebView2 jetable, jamais ecrit dans la session.
    /// Il ne survit donc pas au redemarrage, et c'est exactement ce qu'on lui demande.
    #[serde(default)]
    pub prive: bool,
}

/// Ce qu'un fil cloisonne a en propre.
///
/// WebView2 n'active une extension que pour un **profil** entier, jamais pour un onglet : un fil
/// qui veut ses propres extensions doit donc avoir son propre profil. C'est aussi ce qui separe
/// ses connexions — un compte ouvert dans la cloison ne l'est pas ailleurs, et inversement.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cloison {
    /// Nom du profil WebView2 (`cloison-<id du fil>`). Son dossier vit dans le profil WebView2
    /// de Trame et survit au decloisonnement : recloisonner retrouve les connexions.
    pub profil: String,
    /// Extensions Chrome installees (identifiants) actives dans ce fil.
    #[serde(default)]
    pub extensions: Vec<String>,
}

impl Cloison {
    pub fn pour_fil(id: ThreadId) -> Self {
        Cloison {
            profil: format!("cloison-{id}"),
            extensions: Vec::new(),
        }
    }
}

impl Fil {
    pub fn neuf(id: ThreadId, nom: String, now: u64) -> Self {
        Fil {
            id,
            nom,
            auto_nom: true,
            cree_le: now,
            actif_le: now,
            replie: false,
            cloison: None,
            prive: false,
        }
    }

    /// Un fil de **navigation privee** : profil WebView2 jetable, onglets jamais ecrits dans la
    /// session, profil efface a la fermeture. Il ne survit pas au redemarrage, par definition.
    pub fn prive(id: ThreadId, now: u64) -> Self {
        Fil {
            id,
            nom: "Navigation privée".into(),
            auto_nom: false,
            cree_le: now,
            actif_le: now,
            replie: false,
            cloison: None,
            prive: true,
        }
    }
}

/// La session telle qu'elle doit etre **ecrite sur le disque** : sans les fils prives, sans
/// leurs onglets, et sans l'onglet actif s'il appartenait a l'un d'eux.
///
/// C'est une fonction pure, et c'est voulu : la regle « une navigation privee ne laisse aucune
/// trace » se verifie alors par un test unitaire, au lieu de dependre d'un chemin de code.
pub fn session_sans_prives(session: &Session) -> Session {
    let prives: Vec<ThreadId> = session.fils.iter().filter(|f| f.prive).map(|f| f.id).collect();
    if prives.is_empty() {
        return session.clone();
    }
    let mut propre = session.clone();
    propre.fils.retain(|f| !f.prive);
    propre.onglets.retain(|o| !prives.contains(&o.fil));
    // L'onglet actif d'un fil prive ne doit pas rester « actif » dans un fichier qui ne le
    // contient pas : au redemarrage, Trame chercherait un onglet inexistant.
    if propre.actif.map(|a| !propre.onglets.iter().any(|o| o.id == a)).unwrap_or(false) {
        propre.actif = propre.onglets.first().map(|o| o.id);
    }
    // Le cote a cote non plus.
    if let Some((g, d)) = propre.cote {
        let present = |id: TabId| propre.onglets.iter().any(|o| o.id == id);
        if !present(g) || !present(d) {
            propre.cote = None;
        }
    }
    propre
}

/// Un onglet tel qu'il est scelle dans une capsule.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OngletCapsule {
    pub url: String,
    #[serde(default)]
    pub titre: String,
    #[serde(default)]
    pub defilement: f64,
    #[serde(default)]
    pub a_lire: bool,
    #[serde(default = "vitalite_par_defaut")]
    pub vitalite: f32,
}

/// Fil scelle, deplacable d'une machine a l'autre (fichier JSON lisible).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Capsule {
    pub version: u32,
    pub nom: String,
    pub cree_le: u64,
    pub onglets: Vec<OngletCapsule>,
}

/// Session persistee.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub onglets: Vec<Onglet>,
    #[serde(default)]
    pub fils: Vec<Fil>,
    #[serde(default)]
    pub actif: Option<TabId>,
    #[serde(default)]
    pub rail_replie: bool,
    #[serde(default)]
    pub prochain_onglet: TabId,
    #[serde(default)]
    pub prochain_fil: ThreadId,
    /// Deux onglets affiches cote a cote (gauche, droite), quand l'un d'eux est actif.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cote: Option<(TabId, TabId)>,
    /// Part de la largeur donnee a la page de gauche (0,2 a 0,8).
    #[serde(default = "ratio_defaut")]
    pub ratio_cote: f64,
    /// Le defilement d'une page du cote a cote entraine l'autre.
    #[serde(default)]
    pub defilement_lie: bool,
}

fn ratio_defaut() -> f64 {
    0.5
}

impl Session {
    /// Range un fil juste avant `avant` (`None` : en dernier).
    ///
    /// L'ordre des fils n'est pas un detail d'affichage : c'est `session.fils` lui-meme, donc il
    /// survit au redemarrage, et c'est lui qui ordonne **les deux** surfaces — les groupes du rail
    /// et les bandes de la trame. Une seule liste, une seule verite.
    ///
    /// Rend `true` si l'ordre a reellement change : un depot sur place (devant le fil lui-meme, ou
    /// juste apres lui) ne doit ni salir la session ni faire redessiner l'interface.
    pub fn deplacer_fil(&mut self, id: ThreadId, avant: Option<ThreadId>) -> bool {
        if avant == Some(id) {
            return false;
        }
        let Some(index) = self.fils.iter().position(|f| f.id == id) else {
            return false;
        };
        let fil = self.fils.remove(index);
        // Un `avant` qui ne designe plus rien (fil ferme entre-temps) vaut « en dernier » :
        // deposer un groupe ne doit jamais le faire disparaitre.
        let cible = avant
            .and_then(|a| self.fils.iter().position(|f| f.id == a))
            .unwrap_or(self.fils.len());
        self.fils.insert(cible, fil);
        cible != index
    }
}

/// Teinte par defaut de la coquille : l'aspect d'origine, celui de `:root`.
fn theme_defaut() -> String {
    "defaut".into()
}

/// Reglages du navigateur, persistes dans `reglages.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reglages {
    /// Teinte de la coquille : « defaut », une teinte predefinie, ou « dynamique ».
    #[serde(default = "theme_defaut")]
    pub theme: String,
    /// Identifiant du moteur de recherche (`urls::MOTEURS`).
    #[serde(default = "moteur_defaut")]
    pub moteur: String,
    /// Afficher la barre d'extensions sous la Couture.
    #[serde(default = "vrai")]
    pub barre_extensions: bool,
    /// Plein ecran d'une video (YouTube…) : `page` (la zone de la page seulement, comme
    /// WebView2 le fait seul), `fenetre` (toute la fenetre de Trame, rail et barre caches, la
    /// fenetre garde sa taille) ou `ecran` (en plus, la fenetre passe en plein ecran Windows).
    #[serde(default = "plein_ecran_defaut")]
    pub plein_ecran: String,
    /// Barre de la fenetre : `bande` (boutons reduire, agrandir, fermer au bout de la barre
    /// d'adresse, comme Opera GX), `bandeau` (bande fine aux couleurs de Trame au-dessus de
    /// tout), `rail` (trois pastilles en haut du rail) ou `windows` (la barre de titre de
    /// Windows). Les trois premiers retirent la barre de Windows.
    #[serde(default = "barre_fenetre_defaut")]
    pub barre_fenetre: String,
    /// Rail replie, acces rapides : `cases` (icones nues, l'aspect d'origine), `socle` (posees sur
    /// un socle en relief), `ronds` (pastilles rondes) ou `grille` (lanceur 2 x 2). Choix de
    /// Clement sur `docs/maquettes/rail-replie-acces.html` (2026-11-23).
    #[serde(default = "rail_acces_defaut")]
    pub rail_acces: String,
    /// Rail replie, groupes d'onglets : `etiquettes` (nom du groupe en couleur, l'origine),
    /// `cartes` (chaque groupe dans une carte teintee) ou `trait` (un trait de couleur, sans nom).
    #[serde(default = "rail_onglets_defaut")]
    pub rail_onglets: String,
    /// Endormir automatiquement les onglets refroidis.
    #[serde(default = "vrai")]
    pub veille_auto: bool,
    /// Nombre maximal de webviews vivantes (hors surfaces d'interface).
    #[serde(default = "budget_defaut")]
    pub budget: u32,
    /// Choix de l'utilisateur par extension Trame : identifiant -> allumee (`true`) ou coupee
    /// (`false`). Le manifeste ne donne qu'un defaut (`enabled_by_default`) ; ce qui doit
    /// survivre au redemarrage, c'est ce choix-ci, **dans les deux sens** : une extension
    /// livree eteinte qu'on allume doit rester allumee.
    #[serde(default)]
    pub extensions_etat: BTreeMap<String, bool>,
    /// Ancien emplacement de ce choix (une liste d'extensions coupees), ecrit par les versions
    /// precedentes. Relu une fois pour migrer (cf. `Reglages::migrer_extensions`), plus ecrit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions_desactivees: Vec<String>,
    /// Extensions Chrome epinglees dans la barre (leur popup s'ouvre dans le panneau droit).
    #[serde(default)]
    pub extensions_epinglees: Vec<String>,
    /// Passer en « memoire basse » (WebView2 `MemoryUsageTargetLevel = Low`) un onglet reveille
    /// mais cache depuis un moment : il reste ouvert, a sa place, mais le moteur rend ce qu'il
    /// peut de sa memoire. C'est le palier entre « ouvert » et « en veille ».
    #[serde(default = "vrai")]
    pub memoire_basse: bool,
    /// Le budget d'onglets ouverts est un **plafond** : quand la memoire libre du PC passe sous
    /// la reserve, Trame endort les onglets les plus froids, sans jamais depasser ce plafond.
    #[serde(default = "vrai")]
    pub budget_auto: bool,
    /// Cout memoire mesure de chaque extension Chrome (identifiant -> mesure), par difference
    /// au moment ou elle s'allume ou s'eteint dans le profil principal.
    #[serde(default)]
    pub extensions_cout: BTreeMap<String, CoutExtension>,
    /// Retirer des adresses les parametres de pistage (`urls::nettoyer`).
    #[serde(default = "vrai")]
    pub nettoyer_adresses: bool,
    /// Garder les identifiants d'affiliation (`tag=`...), qui remunerent un createur.
    #[serde(default = "vrai")]
    pub garder_affiliation: bool,
    /// Protection anti-pistage de WebView2 : "aucune", "equilibree" ou "stricte".
    #[serde(default = "pistage_defaut")]
    pub anti_pistage: String,
    /// Le passage unique « stricte » -> « equilibree » de la 0.4.104 est fait
    /// (`Reglages::migrer_pistage`) : un « stricte » choisi ensuite est garde.
    #[serde(default)]
    pub pistage_revu: bool,
    /// Le passage unique de la 0.4.105 est fait (`Reglages::migrer_pub_youtube` + regles de pub
    /// du zappeur coupees) : ce qui est rallume ensuite le reste.
    #[serde(default)]
    pub pub_youtube_revue: bool,
    /// Le passage unique de la 0.4.121 (`revoir_noms_zap`) est fait.
    #[serde(default)]
    pub zap_noms_revus: bool,
    /// Portier « tunnel obligatoire » : quand il est allume et qu'aucun tunnel (VPN) n'est monte,
    /// Trame refuse d'ouvrir un site et affiche une page qui explique. Choix de Clement (2026-11-27)
    /// pour ne jamais laisser passer du trafic en clair a son insu.
    #[serde(default)]
    pub tunnel_oblige: bool,
    /// Serveur MCP : quand il est allume, Trame tient un port sur la BOUCLE LOCALE
    /// (`http://127.0.0.1:8796/mcp`, jeton obligatoire) par lequel un agent IA peut LIRE les
    /// fils, les onglets, le texte des pages reveillees et la memoire de lecture. Eteint par
    /// defaut : c'est une porte, elle ne s'ouvre pas toute seule (2026-12-13).
    #[serde(default)]
    pub mcp_actif: bool,
    /// Laisser le serveur MCP decrire les fils CLOISONNES. Une cloison existe pour etre a part
    /// (connexions et extensions separees) : elle reste invisible a l'IA tant que ceci est faux.
    /// La navigation privee, elle, n'est jamais decrite, quel que soit ce reglage.
    #[serde(default)]
    pub mcp_cloisons: bool,
    /// « L'IA peut agir » : second interrupteur du serveur MCP. Allumé, un agent peut ouvrir,
    /// afficher, réveiller, endormir un onglet et sceller un fil (jamais fermer ni effacer).
    /// Éteint par défaut, et sans effet tant que `mcp_actif` est éteint (choix « A », 2026-12-13).
    #[serde(default)]
    pub mcp_actions: bool,
    /// Mettre en pause (scripts, minuteries) un onglet cache depuis `pause_apres_s`, sauf s'il
    /// joue du son.
    #[serde(default = "vrai")]
    pub pause_onglets: bool,
    /// Garder, sur le PC, le texte des pages lues pour les retrouver par une phrase.
    #[serde(default = "vrai")]
    pub memoire_lecture: bool,
    /// Sites (domaines) jamais gardes dans la memoire de lecture.
    #[serde(default)]
    pub lecture_exclus: Vec<String>,
    /// Domaines dont les FENETRES sont autorisees (choix de Clement, 2026-12-13 : « joko marche
    /// pas »). Une extension qui ouvre une fenetre depuis la page est indistinguable d'un popunder
    /// — WebView2 ne dit pas d'ou vient la demande — donc c'est l'utilisateur qui l'autorise, une
    /// fois, depuis le toast (« Toujours autoriser ce site »).
    #[serde(default)]
    pub fenetres_autorisees: Vec<String>,
    /// Paquets de regles du zappeur deja proposes une fois (`paquets_zap`) : un paquet n'est
    /// ajoute qu'une fois, pour qu'une regle que l'utilisateur a supprimee ne revienne pas.
    #[serde(default)]
    pub paquets_zap: Vec<String>,
    /// Dossier des telechargements choisi par l'utilisateur ; vide = le dossier
    /// « Telechargements » de Windows.
    #[serde(default)]
    pub dossier_telechargements: String,
    /// Rangement des telechargements dans des sous-dossiers, au moment ou ils arrivent
    /// (`rangement.rs`). Coupe par defaut.
    #[serde(default)]
    pub rangement: crate::rangement::Rangement,
    /// Sauvegarde automatique du profil : une archive `.trame` deposee dans
    /// `dossier_sauvegardes` toutes les `sauvegarde_heures` heures, sans rien demander.
    #[serde(default)]
    pub sauvegarde_auto: bool,
    /// Dossier des sauvegardes automatiques, choisi par l'utilisateur. **Vide = pas encore
    /// choisi**, et dans ce cas rien ne part : une sauvegarde qu'on ne sait pas ou mettre ne
    /// doit pas atterrir au hasard (le dossier de l'application serait efface par une
    /// desinstallation).
    #[serde(default)]
    pub dossier_sauvegardes: String,
    /// Intervalle entre deux sauvegardes automatiques, en heures.
    #[serde(default = "sauvegarde_heures_defaut")]
    pub sauvegarde_heures: u32,
    /// Nombre de sauvegardes automatiques gardees ; au-dela, les plus anciennes sont effacees
    /// (seulement celles que Trame a ecrites : prefixe et extension verifies).
    #[serde(default = "sauvegarde_garder_defaut")]
    pub sauvegarde_garder: u32,
    /// Astuces au bon moment (`src/aide.rs`) : une seule a la fois, au plus une par jour,
    /// jamais deux fois la meme. Demande de Clement (2026-11-24).
    #[serde(default = "vrai")]
    pub astuces: bool,
    /// Accélération matérielle du moteur (carte graphique). Coupée = `--disable-gpu`, au
    /// prochain démarrage seulement (`App::acceleration_moteur`). Demande de Clément (2026-12-08).
    #[serde(default = "vrai")]
    pub acceleration_materielle: bool,
    /// Astuces deja montrees (identifiants de `ui/notice.js`) : chacune ne sort qu'une fois.
    #[serde(default)]
    pub astuces_vues: Vec<String>,
    /// Instant (ms) de la derniere astuce montree, pour en espacer deux d'au moins un jour.
    #[serde(default)]
    pub astuce_derniere: u64,
    /// Derniere version de Trame qui a demarre sur ce profil : quand elle change, la
    /// verification d'apres mise a jour tourne (`App::verifier_apres_mise_a_jour`).
    #[serde(default)]
    pub version_vue: String,
}

fn sauvegarde_heures_defaut() -> u32 {
    24
}

fn sauvegarde_garder_defaut() -> u32 {
    5
}

/// Frequences proposees pour la sauvegarde automatique, en heures.
pub const SAUVEGARDE_HEURES: [u32; 6] = [1, 3, 12, 24, 72, 168];
/// Nombres de sauvegardes a garder proposes.
pub const SAUVEGARDE_GARDER: [u32; 4] = [3, 5, 10, 20];

fn plein_ecran_defaut() -> String {
    "fenetre".into()
}

fn barre_fenetre_defaut() -> String {
    "bande".into()
}

/// Les styles de barre de fenetre acceptes (`Reglages::barre_fenetre`).
pub const BARRES_FENETRE: [&str; 4] = ["bande", "bandeau", "rail", "windows"];

fn rail_acces_defaut() -> String {
    "cases".into()
}

fn rail_onglets_defaut() -> String {
    "etiquettes".into()
}

/// Styles des acces rapides du rail replie (`Reglages::rail_acces`).
pub const RAIL_ACCES: [&str; 4] = ["cases", "socle", "ronds", "grille"];
/// Styles des groupes d'onglets du rail replie (`Reglages::rail_onglets`).
pub const RAIL_ONGLETS: [&str; 3] = ["etiquettes", "cartes", "trait"];

impl Reglages {
    /// Vide un dossier choisi qui n'est pas un chemin absolu (message d'erreur enregistré par le
    /// sélecteur avant la 0.4.125). Rend vrai si quelque chose a changé.
    pub fn oublier_dossiers_invalides(&mut self) -> bool {
        let mut change = false;
        for d in [&mut self.dossier_sauvegardes, &mut self.dossier_telechargements] {
            if !d.is_empty() && !std::path::Path::new(d.as_str()).is_absolute() {
                d.clear();
                change = true;
            }
        }
        change
    }

    /// Le style des acces du rail replie, ramene a une valeur connue.
    pub fn rail_acces(&self) -> &str {
        if RAIL_ACCES.contains(&self.rail_acces.as_str()) {
            &self.rail_acces
        } else {
            "cases"
        }
    }

    /// Le style des groupes d'onglets du rail replie, ramene a une valeur connue.
    pub fn rail_onglets(&self) -> &str {
        if RAIL_ONGLETS.contains(&self.rail_onglets.as_str()) {
            &self.rail_onglets
        } else {
            "etiquettes"
        }
    }

    /// Le style de barre de fenetre, ramene a une valeur connue.
    pub fn barre_fenetre(&self) -> &str {
        if BARRES_FENETRE.contains(&self.barre_fenetre.as_str()) {
            &self.barre_fenetre
        } else {
            "bande"
        }
    }
}

/// « equilibree » depuis la 0.4.104 (choix de Clement, 2026-11-29) : en « stricte », WebView2
/// refuse depuis youtube.com le temoin publicitaire `ad_status.js`, et YouTube croit a un
/// bloqueur de pub (« De quelles extensions disposez-vous ? »). L'equilibree est le defaut d'Edge.
fn pistage_defaut() -> String {
    "equilibree".to_string()
}

/// Ce qu'une extension coute, mesure et date.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CoutExtension {
    pub mo: f64,
    /// Horodatage de la mesure (ms).
    pub quand: u64,
}

/// Memoire a laisser libre au systeme (Mo) avant de restreindre les onglets ouverts.
pub const RESERVE_MEMOIRE_MO: f64 = 1500.0;
/// Cout d'un onglet ouvert (Mo) : mesure du 2026-11-20, 112 Mo par onglet reveille, arrondi
/// au-dessus pour garder de la marge.
pub const COUT_ONGLET_MO: f64 = 120.0;

/// Nombre d'onglets qu'on peut garder ouverts, d'apres la memoire libre.
///
/// Le resultat est **absolu**, calcule au moment de la mesure : apres avoir endormi des onglets,
/// on attend la mesure suivante (4 s) au lieu de recalculer depuis une memoire libre perimee,
/// ce qui endormirait trop d'onglets d'un coup. Jamais au-dessus du `plafond` choisi par
/// l'utilisateur, jamais sous 2 ; une mesure absente (`dispo_mo <= 0`) laisse le plafond.
pub fn budget_adapte(plafond: usize, ouverts: usize, dispo_mo: f64) -> usize {
    if !dispo_mo.is_finite() || dispo_mo <= 0.0 {
        return plafond;
    }
    let marge = dispo_mo - RESERVE_MEMOIRE_MO;
    let cible = if marge >= 0.0 {
        ouverts + (marge / COUT_ONGLET_MO).floor() as usize
    } else {
        ouverts.saturating_sub((-marge / COUT_ONGLET_MO).ceil() as usize)
    };
    cible.clamp(2, plafond.max(2))
}

fn moteur_defaut() -> String {
    crate::urls::MOTEUR_DEFAUT.to_string()
}

fn vrai() -> bool {
    true
}

fn budget_defaut() -> u32 {
    6
}

impl Reglages {
    /// L'intervalle de sauvegarde, ramene a une valeur raisonnable : sous l'heure on
    /// ecraserait le disque, au-dela d'une semaine ce n'est plus une sauvegarde.
    pub fn sauvegarde_heures_bornees(&self) -> u32 {
        self.sauvegarde_heures.clamp(1, 168)
    }

    /// Le nombre de sauvegardes gardees, borne : zero effacerait la sauvegarde qu'on vient
    /// d'ecrire (le contraire du but), et au-dela de 50 le dossier devient un archiveur.
    pub fn sauvegarde_garder_bornees(&self) -> u32 {
        self.sauvegarde_garder.clamp(1, 50)
    }

    /// Vrai si la sauvegarde automatique peut reellement tourner : l'interrupteur **et** un
    /// dossier choisi.
    pub fn sauvegarde_auto_prete(&self) -> bool {
        self.sauvegarde_auto && !self.dossier_sauvegardes.trim().is_empty()
    }

    /// Borne le budget : en dessous de 2, la navigation devient penible ; au-dela de 16,
    /// la veille ne sert plus a rien sur une machine a 8 Go.
    pub fn budget_borne(&self) -> usize {
        self.budget.clamp(2, 16) as usize
    }

    /// Etat effectif d'une extension : le choix memorise s'il existe, sinon le defaut du
    /// manifeste. Une seule question a poser, un seul endroit pour y repondre.
    pub fn extension_active(&self, id: &str, defaut: bool) -> bool {
        self.extensions_etat.get(id).copied().unwrap_or(defaut)
    }

    /// Memorise le choix de l'utilisateur pour une extension, dans les deux sens.
    pub fn memoriser_extension(&mut self, id: &str, actif: bool) {
        self.extensions_etat.insert(id.to_string(), actif);
    }

    /// Reprend l'ancien champ `extensions_desactivees` dans la carte des choix explicites.
    ///
    /// Sans cela, un profil ecrit par une version precedente rouvrirait les extensions que
    /// l'utilisateur avait coupees. Rend le nombre de choix repris.
    pub fn migrer_extensions(&mut self) -> usize {
        let anciennes: Vec<String> = self.extensions_desactivees.drain(..).collect();
        for id in &anciennes {
            // Un choix explicite deja present est plus recent : on ne l'ecrase pas.
            self.extensions_etat.entry(id.clone()).or_insert(false);
        }
        anciennes.len()
    }

    /// Passage unique de l'anti-pistage « stricte » a « equilibree » (0.4.104, voir
    /// `pistage_defaut`). `None` : deja fait, rien a ecrire ; `Some(change)` : le drapeau vient
    /// d'etre pose (reglages a ecrire), `change` dit si le niveau a bouge.
    pub fn migrer_pistage(&mut self) -> Option<bool> {
        if self.pistage_revu {
            return None;
        }
        self.pistage_revu = true;
        let change = self.anti_pistage == "stricte";
        if change {
            self.anti_pistage = pistage_defaut();
        }
        Some(change)
    }

    /// Passage unique de la 0.4.105 : le saute-pub est coupe (YouTube repere les pubs
    /// accelerees et bloque la lecture). `None` : deja fait ; `Some(etait_allume)` : le drapeau
    /// vient d'etre pose (reglages a ecrire). Les regles de pub du zappeur sont coupees a cote,
    /// par `couper_regles_pub`, au meme moment.
    pub fn migrer_pub_youtube(&mut self) -> Option<bool> {
        if self.pub_youtube_revue {
            return None;
        }
        self.pub_youtube_revue = true;
        // Sans choix enregistre, le saute-pub etait allume (defaut du manifeste jusqu'a la 3.0).
        let etait_allume = self.extension_active("saute-pub", true);
        self.memoriser_extension("saute-pub", false);
        Some(etait_allume)
    }
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages {
            theme: theme_defaut(),
            moteur: moteur_defaut(),
            barre_extensions: true,
            plein_ecran: plein_ecran_defaut(),
            barre_fenetre: barre_fenetre_defaut(),
            rail_acces: rail_acces_defaut(),
            rail_onglets: rail_onglets_defaut(),
            veille_auto: true,
            budget: budget_defaut(),
            extensions_etat: BTreeMap::new(),
            extensions_desactivees: Vec::new(),
            extensions_epinglees: Vec::new(),
            memoire_basse: true,
            budget_auto: true,
            extensions_cout: BTreeMap::new(),
            nettoyer_adresses: true,
            garder_affiliation: true,
            anti_pistage: pistage_defaut(),
            // Un profil neuf part deja de l'equilibree : rien a revoir.
            pistage_revu: true,
            // Ni regle de pub ni saute-pub allume dans un profil neuf.
            pub_youtube_revue: true,
            // Un profil neuf n'a pas de regle choisie avant la 0.4.121.
            zap_noms_revus: true,
        tunnel_oblige: false,
        // La porte de l'IA reste fermee tant qu'on ne l'ouvre pas, et une cloison reste a part.
        mcp_actif: false,
        mcp_cloisons: false,
        mcp_actions: false,
            pause_onglets: true,
            memoire_lecture: true,
            lecture_exclus: Vec::new(),
            fenetres_autorisees: Vec::new(),
            paquets_zap: Vec::new(),
            dossier_telechargements: String::new(),
            rangement: crate::rangement::Rangement::default(),
            sauvegarde_auto: false,
            dossier_sauvegardes: String::new(),
            sauvegarde_heures: sauvegarde_heures_defaut(),
            sauvegarde_garder: sauvegarde_garder_defaut(),
            astuces: true,
            acceleration_materielle: true,
            astuces_vues: Vec::new(),
            astuce_derniere: 0,
            version_vue: String::new(),
        }
    }
}

/// Une regle de masquage : un selecteur CSS cache, sur un domaine donne.
///
/// C'est l'equivalent du « zappeur » d'un bloqueur de publicite : l'utilisateur designe un
/// element dans la page, Trame en fait une regle qu'il peut relire, couper ou supprimer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegleZap {
    /// Domaine enregistrable (`youtube.com`). Vide = tous les sites (a eviter). Absent d'une
    /// regle importee : le site affiche (`regles_importees`).
    #[serde(default)]
    pub domaine: String,
    #[serde(default)]
    pub selecteur: String,
    /// Libelle lisible, facultatif (ce que l'element semblait etre).
    #[serde(default)]
    pub libelle: String,
    #[serde(default = "vrai")]
    pub actif: bool,
    /// Condition de texte : seuls les elements du selecteur dont le texte vaut exactement ceci
    /// sont caches (la puce « Shorts » des filtres de YouTube n'a aucun attribut qui la
    /// distingue). Le CSS ne sait pas lire un texte : ces regles passent par le script vivant.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub texte: String,
    /// Paquet d'origine (`youtube-sans-shorts`…), vide pour une regle faite a la main.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub paquet: String,
    /// Derniere fois (ms) que la regle a attrape au moins un element : une regle qui n'attrape
    /// plus rien depuis longtemps est sans doute cassee (le site a change ses noms).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub vu_le: u64,
    /// Ce que la regle fait de l'element : vide = masquer (le zappeur d'origine), sinon
    /// `elargir`, `replier`, `garder` (seulement ceci), `texte` (le reecrire), `style`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    /// Parametre de l'action : le nouveau texte (`texte`), ou les declarations (`style`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub valeur: String,
    /// Repere par le TITRE (2026-12-07, demande de Clement) : seuls les elements du selecteur dont
    /// le titre visible vaut ceci sont caches (« le rayon intitule Jeux integres »), au lieu d'une
    /// position (« le 2e rayon ») qui designe autre chose des que le site change l'ordre. Comme
    /// `texte`, le CSS ne sait pas le lire : c'est le script vivant qui cache.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub titre: String,
    /// Seulement sur cette page du site (chemin exact, sans `?…`), vide = tout le site.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chemin: String,
    /// Vignette de l'element au moment du choix : nom du fichier dans `zap-apercus/` du profil.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub apercu: String,
}

/// Un chemin de page utilisable dans un attribut CSS (`html[data-trame-chemin="…"]`) : il commence
/// par `/`, sans guillemet ni caractere qui fermerait le selecteur. `None` sinon.
pub fn chemin_sur(chemin: &str) -> Option<String> {
    let c = chemin.trim();
    let ok = c.starts_with('/')
        && c.len() <= 200
        && c.chars().all(|ch| ch.is_ascii_alphanumeric() || "/_-.~%+@!$&*,;:=".contains(ch));
    ok.then(|| c.to_string())
}

/// Le genre d'element que designe un selecteur, en francais : « Rayon », « Vignette », « Pub »…
/// Meme table que `genreDe` dans `ui/zap-choisir.js` (qui nomme les nouvelles regles).
pub fn genre_selecteur(selecteur: &str) -> &'static str {
    // L'element vise est le dernier maillon ; le plus parlant est la derniere balise du site
    // (`ytd-rich-shelf-renderer`), sinon la derniere balise tout court.
    let balises: Vec<String> = selecteur
        .split_whitespace()
        .map(|m| m.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let tag = balises
        .iter()
        .rev()
        .find(|t| t.contains('-'))
        .or_else(|| balises.last())
        .map(String::as_str)
        .unwrap_or("");
    genre_de(tag, &selecteur.to_ascii_lowercase())
}

/// Table des genres : la balise, puis les mots de ses classes et identifiants.
pub fn genre_de(tag: &str, mots: &str) -> &'static str {
    // Mots entiers seulement : « pub » ne doit pas attraper « public », ni « ad » « header ».
    const PUB: [&str; 11] = ["ad", "ads", "pub", "pubs", "advert", "advertisement", "sponsor", "sponsored", "promo", "banner", "publicite"];
    let est_pub = |texte: &str| texte.split(|c: char| !c.is_ascii_alphanumeric()).any(|m| PUB.contains(&m));
    if est_pub(tag) || est_pub(mots) {
        return "Pub";
    }
    let cas: &[(&[&str], &str)] = &[
        (&["shelf", "section-renderer", "carousel", "rayon"], "Rayon"),
        (&["video-renderer", "lockup", "rich-item", "grid-video", "thumbnail"], "Vignette"),
        (&["guide-entry"], "Entrée du menu"),
        (&["chip"], "Filtre"),
        (&["tab"], "Onglet"),
        (&["comment"], "Commentaires"),
        (&["masthead", "header"], "En-tête"),
    ];
    for (motifs, nom) in cas {
        if motifs.iter().any(|m| tag.contains(m)) {
            return nom;
        }
    }
    match tag {
        "nav" => "Menu",
        "aside" => "Colonne",
        "footer" => "Pied de page",
        "header" => "En-tête",
        "img" | "picture" | "svg" => "Image",
        "video" => "Vidéo",
        "iframe" => "Cadre",
        "button" => "Bouton",
        "a" => "Lien",
        "form" => "Formulaire",
        "ul" | "ol" => "Liste",
        "li" => "Élément de liste",
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "Titre",
        "p" => "Paragraphe",
        "span" => "Texte",
        _ => "Bloc",
    }
}

/// Les actions qu'une regle sait faire, avec leur nom affiche.
pub const ACTIONS_ZAP: &[(&str, &str)] = &[
    ("", "masqué"),
    ("elargir", "élargi"),
    ("replier", "replié"),
    ("garder", "seul gardé"),
    ("texte", "texte réécrit"),
    ("style", "restylé"),
    ("haut", "remonté en premier"),
    ("bas", "descendu en dernier"),
];

/// Nom de domaine saisi a la main (« Copier vers… ») ramene a la forme des regles : sans
/// schema, sans chemin, sans `www.`, en minuscules. `None` si ce n'est pas un domaine.
pub fn domaine_saisi(saisie: &str) -> Option<String> {
    let mut d = saisie.trim().to_ascii_lowercase();
    if let Some(pos) = d.find("://") {
        d = d[pos + 3..].to_string();
    }
    let d = d.split(['/', '?', '#', ':']).next().unwrap_or("");
    let d = d.strip_prefix("www.").unwrap_or(d);
    let valide = d.contains('.')
        && d.len() <= 253
        && !d.starts_with('.')
        && !d.ends_with('.')
        && d.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    valide.then(|| d.to_string())
}

/// Copie les regles d'un domaine vers un autre, sans doublon. Les copies ne sont rattachees a
/// aucun paquet (le paquet reste celui du site d'origine). Rend le nombre de regles copiees.
pub fn copier_regles_zap(regles: &mut Vec<RegleZap>, de: &str, vers: &str) -> usize {
    let a_copier: Vec<RegleZap> = regles.iter().filter(|r| r.domaine == de).cloned().collect();
    let mut n = 0;
    for mut r in a_copier {
        r.domaine = vers.to_string();
        r.paquet.clear();
        r.vu_le = 0;
        let doublon = regles.iter().any(|e| {
            e.domaine == r.domaine && e.selecteur == r.selecteur && e.texte == r.texte && e.action == r.action && e.valeur == r.valeur
        });
        if !doublon {
            regles.push(r);
            n += 1;
        }
    }
    n
}

/// Regles importees depuis un texte JSON (une liste, comme `zap.json`, ou un seul objet).
/// Chaque regle est controlee : action connue, selecteur non vide, domaine valide ou vide
/// (alors le domaine `par_defaut`), champs bornes. Au plus 300 regles.
pub fn regles_importees(texte: &str, par_defaut: &str) -> Result<Vec<RegleZap>, String> {
    let valeur: serde_json::Value =
        serde_json::from_str(texte.trim()).map_err(|e| format!("texte illisible : {e}"))?;
    let liste = match valeur {
        serde_json::Value::Array(l) => l,
        o @ serde_json::Value::Object(_) => vec![o],
        _ => return Err("il faut une liste de règles".into()),
    };
    let borne = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
    let mut out = Vec::new();
    for v in liste.into_iter().take(300) {
        let Ok(r) = serde_json::from_value::<RegleZap>(v) else { continue };
        if r.selecteur.trim().is_empty() || !ACTIONS_ZAP.iter().any(|(a, _)| *a == r.action) {
            continue;
        }
        let domaine = if r.domaine.trim().is_empty() {
            par_defaut.to_string()
        } else {
            match domaine_saisi(&r.domaine) {
                Some(d) => d,
                None => continue,
            }
        };
        out.push(RegleZap {
            domaine,
            selecteur: borne(&r.selecteur, 400),
            libelle: borne(&r.libelle, 80),
            texte: borne(&r.texte, 80),
            valeur: borne(&r.valeur, 200),
            titre: borne(&r.titre, 80),
            chemin: chemin_sur(&r.chemin).unwrap_or_default(),
            // Une vignette importee designerait un fichier d'un autre profil.
            apercu: String::new(),
            vu_le: 0,
            paquet: String::new(),
            ..r
        });
    }
    if out.is_empty() {
        return Err("aucune règle utilisable dans ce texte".into());
    }
    Ok(out)
}

/// Proprietes qu'une regle `style` a le droit de poser : de l'apparence, jamais de position
/// ni de contenu (`content`, `background-image: url(…)` feraient charger ou afficher n'importe
/// quoi). Une valeur ne garde que des caracteres simples.
const PROPRIETES_STYLE: &[&str] = &[
    "color",
    "background-color",
    "font-size",
    "font-weight",
    "line-height",
    "letter-spacing",
    "opacity",
    "filter",
];

/// Declarations `style` nettoyees : `prop: valeur` separees par `;`, proprietes de la liste,
/// valeurs sans `url(`, accolade, chevron, barre oblique inverse ni guillemet.
pub fn style_sur(valeur: &str) -> String {
    let mut out = Vec::new();
    for decl in valeur.split(';') {
        let Some((p, v)) = decl.split_once(':') else { continue };
        let p = p.trim().to_ascii_lowercase();
        let v = v.trim().trim_end_matches("!important").trim();
        if !PROPRIETES_STYLE.contains(&p.as_str()) || v.is_empty() || v.len() > 60 {
            continue;
        }
        if v.to_ascii_lowercase().contains("url(")
            || v.contains(['{', '}', '<', '>', '\\', '"', '\'', ';'])
            || v.chars().any(|c| c.is_control())
        {
            continue;
        }
        out.push(format!("{p}: {v} !important"));
    }
    out.join("; ")
}

fn est_zero(n: &u64) -> bool {
    *n == 0
}

/// Un ensemble de regles pret a l'emploi, pour un site.
pub struct PaquetZap {
    pub id: &'static str,
    pub titre: &'static str,
    /// Mise en garde montree sous le titre ; un paquet qui en a une est livre ETEINT et
    /// demande une confirmation pour s'allumer (« YouTube sans pub », choix de Clement 2026-12-07).
    pub avertissement: &'static str,
    pub regles: Vec<RegleZap>,
}

/// Les paquets livres avec Trame. Selecteurs releves sur YouTube le 2026-11-22 (recherche :
/// grille `grid-shelf-view-model` de 40 Shorts ; menu : `a[href="/shorts/"]` ; puce de filtre
/// sans attribut distinctif, d'ou la condition de texte).
pub fn paquets_zap() -> Vec<PaquetZap> {
    let yt = |selecteur: &str, libelle: &str| RegleZap {
        paquet: "youtube-sans-shorts".into(),
        ..RegleZap::nouvelle("youtube.com", selecteur, libelle)
    };
    // Anime-Sama (releve du 2026-12-07 sur une page d'episode) : encarts « PUBLICITÉ » du site
    // (`.ad-container` : bannieres gauche, droite, carre et bandeau sous le lecteur), pub collee
    // en bas sur petit ecran, et l'annonce qui conseille un bloqueur. Le site ne verifie pas ses
    // encarts (`espion-pub.js` ne fait que noter les onglets ouverts seuls) : lecteurs essayes
    // un par un avec le paquet allume. Les pubs qui s'ouvrent au clic ne sont pas des encarts :
    // c'est `NouvelleFenetre` (app.rs) qui les empeche de remplacer la page.
    let as_ = |selecteur: &str, libelle: &str| RegleZap {
        paquet: "anime-sama-sans-pub".into(),
        ..RegleZap::nouvelle("anime-sama.to", selecteur, libelle)
    };
    vec![
        PaquetZap {
            id: "anime-sama-sans-pub",
            titre: "Anime-Sama sans encarts de pub",
            avertissement: "",
            regles: vec![
                as_(".ad-container", "Encarts « Publicité » (côtés, sous le lecteur)"),
                as_("#pubCollee", "Pub collée en bas de l'écran (petit écran)"),
                as_("iframe.pub-btag", "Cadres de pub"),
                as_("#ctAnnoncePub", "Annonce « Les pubs vous empêchent de regarder ? »"),
            ],
        },
        // YouTube sans pub : les emplacements retires en 0.4.105 (`REGLES_PUB_RETIREES`, cote
        // youtube.com) plus deux encarts. LIVRE ETEINT avec un avertissement : YouTube verifie ces
        // emplacements et peut bloquer la lecture (videos noires chez un fils de Clement le
        // 2026-11-29). Choix de Clement du 2026-12-07 (« option 2 ») : a chacun de l'allumer.
        PaquetZap {
            id: "youtube-sans-pub",
            titre: "YouTube sans encarts de pub",
            avertissement: "Risqué : YouTube peut détecter ces encarts masqués et bloquer la lecture \
                            des vidéos. Si les vidéos restent noires, coupe ce paquet.",
            regles: [
                ("#masthead-ad", "Bannière de pub en tête de l'accueil"),
                ("ytd-ad-slot-renderer", "Annonces dans le fil et les suggestions"),
                ("ytd-display-ad-renderer", "Encarts publicitaires"),
                ("ytd-promoted-sparkles-web-renderer", "Annonces sponsorisées"),
                ("ytd-in-feed-ad-layout-renderer", "Annonces dans le fil"),
                ("ytd-companion-slot-renderer", "Encart à côté du lecteur pendant une pub"),
                ("#player-ads", "Zone de pub à côté du lecteur"),
                ("ytd-merch-shelf-renderer", "Rayon de produits sous la vidéo"),
            ]
            .into_iter()
            .map(|(s, l)| RegleZap {
                paquet: "youtube-sans-pub".into(),
                actif: false,
                ..RegleZap::nouvelle("youtube.com", s, l)
            })
            .collect(),
        },
        PaquetZap {
        id: "youtube-sans-shorts",
        titre: "YouTube sans Shorts",
        avertissement: "",
        regles: vec![
            yt("ytd-rich-shelf-renderer[is-shorts]", "Rayon Shorts (accueil, abonnements)"),
            yt("ytd-rich-section-renderer:has(ytm-shorts-lockup-view-model)", "Section Shorts de l'accueil"),
            yt("ytd-reel-shelf-renderer", "Etageres de Shorts"),
            yt("ytd-rich-item-renderer:has(a[href^=\"/shorts\"])", "Vignettes de Shorts dans le fil"),
            yt("grid-shelf-view-model:has(ytm-shorts-lockup-view-model)", "Grille de Shorts (recherche)"),
            yt("ytd-video-renderer:has(a[href^=\"/shorts/\"])", "Short isole dans les resultats"),
            yt("yt-lockup-view-model:has(a[href^=\"/shorts/\"])", "Short dans les suggestions"),
            yt("ytd-compact-video-renderer:has(a[href^=\"/shorts/\"])", "Short dans les suggestions (ancien)"),
            yt("ytd-guide-entry-renderer:has(a[href=\"/shorts/\"])", "Entree Shorts du menu"),
            yt("ytd-mini-guide-entry-renderer:has(a[href=\"/shorts/\"])", "Entree Shorts du menu replie"),
            yt("yt-tab-shape[tab-title=\"Shorts\"]", "Onglet Shorts d'une chaine"),
            RegleZap {
                texte: "Shorts".into(),
                ..yt("yt-chip-cloud-chip-renderer", "Filtre « Shorts » de la recherche")
            },
        ],
        },
    ]
}

/// Ajoute a `regles` les paquets pas encore proposes (`deja`), sans doublon : une regle
/// identique deja presente est seulement rattachee au paquet. Rend le nombre de regles ajoutees
/// et les paquets traites.
pub fn installer_paquets_zap(regles: &mut Vec<RegleZap>, deja: &[String]) -> (usize, Vec<String>) {
    let mut ajoutees = 0;
    let mut traites = Vec::new();
    for paquet in paquets_zap() {
        if deja.iter().any(|d| d == paquet.id) {
            continue;
        }
        for r in paquet.regles {
            match regles
                .iter_mut()
                .find(|e| e.domaine == r.domaine && e.selecteur == r.selecteur && e.texte == r.texte)
            {
                Some(existante) => {
                    if existante.paquet.is_empty() {
                        existante.paquet = r.paquet.clone();
                    }
                }
                None => {
                    regles.push(r);
                    ajoutees += 1;
                }
            }
        }
        traites.push(paquet.id.to_string());
    }
    (ajoutees, traites)
}

impl RegleZap {
    pub fn nouvelle(domaine: &str, selecteur: &str, libelle: &str) -> Self {
        RegleZap {
            domaine: domaine.to_string(),
            selecteur: selecteur.to_string(),
            libelle: libelle.to_string(),
            actif: true,
            texte: String::new(),
            paquet: String::new(),
            vu_le: 0,
            action: String::new(),
            valeur: String::new(),
            titre: String::new(),
            chemin: String::new(),
            apercu: String::new(),
        }
    }

    /// Repere par position (`:nth-of-type`, `:nth-child`) et sans titre : la regle vise « le 2e
    /// bloc », qui contiendra autre chose si le site change l'ordre.
    pub fn fragile(&self) -> bool {
        self.titre.is_empty() && (self.selecteur.contains(":nth-of-type(") || self.selecteur.contains(":nth-child("))
    }

    /// Le CSS de la regle numero `index` dans la page. Deux conditions posees par le script
    /// vivant sur `<html>` : `data-trame-montre` (la regle est montree le temps d'un survol ou
    /// d'un appui sur l'œil du panneau) et `data-trame-chemin` (la page ouverte, pour une regle
    /// limitee a une page).
    pub fn css_indexe(&self, index: usize) -> String {
        if !self.titre.is_empty() {
            return String::new(); // le script vivant s'en charge
        }
        let mut pre = format!("html:not([data-trame-montre~=\"{index}\"])");
        if let Some(c) = chemin_sur(&self.chemin) {
            pre.push_str(&format!("[data-trame-chemin=\"{c}\"]"));
        }
        let brut = self.css();
        if brut.is_empty() {
            return brut;
        }
        // `css()` commence par le selecteur (ou par `body …` pour « garder ») : on le place sous
        // `pre`. `:is()` garde une liste de selecteurs (`a, b`) entiere sous la condition.
        let (tete, corps) = match brut.find(" {") {
            Some(p) => brut.split_at(p),
            None => return brut,
        };
        if self.action == "garder" {
            format!("{pre} {tete}{corps}")
        } else {
            format!("{pre} :is({tete}){corps}")
        }
    }

    /// Nom affiche de l'action (« masqué », « élargi »…).
    pub fn nom_action(&self) -> &'static str {
        ACTIONS_ZAP
            .iter()
            .find(|(a, _)| *a == self.action)
            .map(|(_, n)| *n)
            .unwrap_or("masqué")
    }

    /// Selecteur nettoye : on ne garde que ce qui precede la premiere accolade.
    ///
    /// Sans cela, un selecteur contenant `{` ou `}` referme le bloc CSS et **casse toutes les
    /// regles suivantes** de la page. Tronquer est plus sur que filtrer : `a} b { color: red`
    /// filtré donnerait `a b color: red`, un selecteur invalide que le navigateur jette en
    /// silence — la regle ne servirait a rien.
    pub fn selecteur_sur(&self) -> String {
        let coupe = self
            .selecteur
            .split(['{', '}'])
            .next()
            .unwrap_or("")
            .to_string();
        coupe
            .chars()
            .filter(|c| !matches!(c, '<' | '>') && !c.is_control())
            .collect::<String>()
            .trim()
            .to_string()
    }

    pub fn css(&self) -> String {
        let selecteur = self.selecteur_sur();
        // Une condition de texte ne s'exprime pas en CSS : le script vivant s'en charge.
        if selecteur.is_empty() || !self.texte.is_empty() {
            return String::new();
        }
        match self.action.as_str() {
            "" => format!("{selecteur} {{ display: none !important; }}"),
            "elargir" => format!(
                "{selecteur} {{ width: 100% !important; max-width: none !important; flex: 1 1 auto !important; }}"
            ),
            // Replie : une bande de 2,6 lignes, attenuee ; le script vivant deplie au clic.
            "replier" => format!(
                "{selecteur}:not([data-trame-deplie]) {{ max-height: 2.6em !important; overflow: hidden !important; opacity: .55 !important; cursor: zoom-in !important; }}"
            ),
            // Seulement ceci : tout ce qui n'est ni l'element, ni dedans, ni autour, disparait.
            // `:has()` ne s'imbrique pas : un selecteur qui en contient deja un est refuse.
            "garder" if !selecteur.contains(":has(") => format!(
                "body :not(:has({selecteur})):not({selecteur}):not({selecteur} *) {{ display: none !important; }}"
            ),
            // Deplacer sans toucher au document : `order` reordonne un enfant de flex ou de grille
            // (le selecteur ne le propose que la). Ailleurs, la regle est sans effet, sans casse.
            "haut" => format!("{selecteur} {{ order: -9999 !important; }}"),
            "bas" => format!("{selecteur} {{ order: 9999 !important; }}"),
            "style" => {
                let decl = style_sur(&self.valeur);
                if decl.is_empty() {
                    String::new()
                } else {
                    format!("{selecteur} {{ {decl}; }}")
                }
            }
            _ => String::new(),
        }
    }
}

/// Jeu de regles par defaut, ecrit au premier lancement.
///
/// Selecteurs YouTube publics et stables (cales sur les composants de la page) ; ils peuvent
/// changer un jour — c'est justement pour cela que le panneau permet de les corriger a la main
/// plutot que de les cacher dans un binaire. Plus aucune regle de pub depuis la 0.4.105 : voir
/// [`REGLES_PUB_RETIREES`].
pub fn regles_par_defaut() -> Vec<RegleZap> {
    let mut out = Vec::new();
    let mut ajouter = |domaine: &str, selecteur: &str, libelle: &str| {
        out.push(RegleZap::nouvelle(domaine, selecteur, libelle));
    };
    ajouter("youtube.com", "ytd-rich-shelf-renderer[is-shorts]", "Rayon Shorts (accueil)");
    ajouter("youtube.com", "ytd-reel-shelf-renderer", "Etageres de Shorts");
    ajouter("youtube.com", "ytd-rich-item-renderer:has(a[href^=\"/shorts\"])", "Vignettes de Shorts");
    out
}

/// Regles de pub livrees par defaut jusqu'a la 0.4.104 : `(domaine, selecteur)`.
///
/// YouTube verifie que ses emplacements de pub sont affiches (banniere de tete, encart a cote
/// du lecteur pendant une pub, annonces du fil — que `[class*="-ad-slot"]` attrape aussi par
/// leurs `style-scope ytd-ad-slot-renderer`) ; caches, il bloque la lecture : « La lecture des
/// videos est bloquee si le bloqueur de publicite est active » (fils de Clement, 2026-11-29 ;
/// tout couper a remis toutes les videos). Choix de Clement : rien dans Trame ne bloque plus la
/// pub sur YouTube. Coupees une fois dans les profils existants (`couper_regles_pub`).
pub const REGLES_PUB_RETIREES: [(&str, &str); 9] = [
    ("youtube.com", "#masthead-ad"),
    ("youtube.com", "ytd-ad-slot-renderer"),
    ("youtube.com", "ytd-display-ad-renderer"),
    ("youtube.com", "ytd-promoted-sparkles-web-renderer"),
    ("youtube.com", "ytd-in-feed-ad-layout-renderer"),
    ("youtube.com", "ytd-companion-slot-renderer"),
    ("", "ins.adsbygoogle"),
    ("", "[id^=\"div-gpt-ad\"]"),
    ("", "[class*=\"-ad-slot\"]"),
];

/// Remise au propre des noms, une seule fois (2026-12-07, point 8 de la maquette « masquer ») :
/// une regle choisie au clic avant la 0.4.121 porte le TEXTE que l'element avait ce jour-la
/// (« Skincare Time: Makeover ASMR »), alors qu'elle vise une position (« le 2e rayon ») qui en
/// contient un autre depuis. Ces regles-la (faites a la main, reperees par position) recoivent un
/// nom qui dit ce qu'elles visent vraiment ; l'ancien texte reste lisible. Rien n'est supprime ni
/// coupe. Rend le nombre de regles renommees.
pub fn revoir_noms_zap(regles: &mut [RegleZap]) -> usize {
    let mut n = 0;
    for r in regles.iter_mut().filter(|r| r.paquet.is_empty() && r.fragile()) {
        let genre = genre_selecteur(&r.selecteur);
        // La position la plus haute dans le selecteur : celle du bloc qui compte.
        let rang = r
            .selecteur
            .split(":nth-of-type(")
            .nth(1)
            .or_else(|| r.selecteur.split(":nth-child(").nth(1))
            .and_then(|s| s.split(')').next())
            .and_then(|s| s.trim().parse::<u32>().ok());
        let ancien: String = r.libelle.chars().take(40).collect();
        let base = match rang {
            Some(1) => format!("{genre} en 1re position"),
            Some(k) => format!("{genre} en {k}e position"),
            None => genre.to_string(),
        };
        r.libelle = if ancien.trim().is_empty() || ancien.contains("position") {
            base
        } else {
            format!("{base} (contenait « {} » lors du choix)", ancien.trim())
        };
        n += 1;
    }
    n
}

/// Coupe (sans les supprimer : on peut les rallumer) les regles de [`REGLES_PUB_RETIREES`]
/// encore allumees. Rend le nombre de regles coupees.
pub fn couper_regles_pub(regles: &mut [RegleZap]) -> usize {
    let mut coupees = 0;
    for r in regles.iter_mut().filter(|r| r.actif) {
        if REGLES_PUB_RETIREES.iter().any(|(d, s)| r.domaine == *d && r.selecteur == *s) {
            r.actif = false;
            coupees += 1;
        }
    }
    coupees
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntreeHistorique {    pub url: String,
    #[serde(default)]
    pub titre: String,
    pub ts: u64,
}

/// Manifeste d'extension (`manifest.json`).
#[derive(Clone, Debug, Deserialize)]
pub struct Manifeste {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    /// Motifs `*://*.exemple.fr/*`.
    #[serde(default)]
    pub matches: Vec<String>,
    #[serde(default)]
    pub js: Vec<String>,
    #[serde(default)]
    pub css: Vec<String>,
    /// Scripts injectes au **debut** de chaque document qui correspond (avant les scripts de la
    /// page, dans son monde). Pour agir avant le site (ex. retirer les pubs d'une reponse avant
    /// que le lecteur ne la lise). Pris en compte a la creation d'un onglet.
    #[serde(default)]
    pub js_debut: Vec<String>,
    /// Adresses refusees au niveau reseau tant que l'extension est allumee
    /// (motifs `*://*.exemple.fr/chemin*`, comme `matches`).
    #[serde(default)]
    pub bloquer: Vec<String>,
    /// Seul `document_end` est honore (cf. docs/FORMAT-EXTENSION.md).
    #[serde(default = "run_at_defaut")]
    pub run_at: String,
    /// Couleur d'accent dans l'interface.
    #[serde(default)]
    pub accent: Option<String>,
    /// Activee au premier chargement. Une extension qui modifie l'apparence des pages doit
    /// etre livree desactivee : c'est a l'utilisateur de l'allumer.
    #[serde(default = "vrai")]
    pub enabled_by_default: bool,
}

fn run_at_defaut() -> String {
    "document_end".to_string()
}

/// Extension chargee (manifeste + fichiers lus).
#[derive(Clone, Debug)]
pub struct Extension {
    pub id: String,
    pub dossier: std::path::PathBuf,
    pub manifeste: Manifeste,
    pub js: Vec<String>,
    /// Contenu des scripts `js_debut`.
    pub js_debut: Vec<String>,
    pub css: String,
    pub active: bool,
    /// Motifs deja compiles (`hote`, `chemin`).
    pub motifs: Vec<Motif>,
    /// Motifs `bloquer` compiles, avec leur texte d'origine (filtre WebView2).
    pub bloque: Vec<(String, Motif)>,
}

#[derive(Clone, Debug)]
pub struct Motif {
    pub tout_schema: bool,
    pub schema: String,
    pub hote: String,
    pub chemin: String,
}

/// Deplace un onglet dans `session.onglets` : c'est CET ordre qui ordonne les onglets dans le
/// rail (chacun filtre par fil), donc le deplacer suffit a le deplacer a l'ecran, et l'ordre
/// survit au redemarrage.
///
/// `avant` : l'onglet devant lequel le poser ; `None` ou un identifiant inconnu = a la fin de son
/// fil. `fil` : le fil d'arrivee (`None` = on garde le sien). Rend vrai si quelque chose a bouge.
pub fn deplacer_onglet(
    session: &mut Session,
    id: TabId,
    avant: Option<TabId>,
    fil: Option<ThreadId>,
) -> bool {
    let Some(position) = session.onglets.iter().position(|o| o.id == id) else {
        return false;
    };
    if avant == Some(id) {
        return false; // deposer devant soi-meme ne fait rien
    }
    let mut onglet = session.onglets.remove(position);
    if let Some(nouveau) = fil {
        onglet.fil = nouveau;
    }
    let index = match avant.and_then(|a| session.onglets.iter().position(|o| o.id == a)) {
        Some(i) => i,
        // Pas de cible : a la fin de son fil. Un fil vide n'a pas de place : on retombe sur la
        // fin de la liste.
        None => session
            .onglets
            .iter()
            .rposition(|o| o.fil == onglet.fil)
            .map(|i| i + 1)
            .unwrap_or(session.onglets.len()),
    };
    let index = index.min(session.onglets.len());
    session.onglets.insert(index, onglet);
    true
}

/// De quel cote d'un cote a cote une page arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cote {
    Gauche,
    Droite,
}

impl Cote {
    /// Le cote demande par l'interface (`"gauche"`, `"droite"`), sinon `None` : c'est la regle
    /// par defaut qui decide, et elle vaut mieux qu'un clic pedagogique.
    pub fn depuis(texte: Option<&str>) -> Option<Cote> {
        match texte {
            Some("gauche") => Some(Cote::Gauche),
            Some("droite") => Some(Cote::Droite),
            _ => None,
        }
    }
}

/// La paire `(gauche, droite)` du cote a cote apres l'arrivee de `nouveau` a cote de l'onglet
/// `actif`. Fonction pure : c'est ici, et nulle part ailleurs, que se decide **ou nait une page
/// dans un cote a cote**.
///
/// La regle, et sa raison (constat de Clement, 2026-11-26 : « ca remplace celle de droite mais
/// celle de gauche ne se remplace jamais » ; l'ancien calcul etait `(actif, nouveau)`, donc la
/// gauche etait toujours « la page ou j'etais » et le cote droit toujours le nouveau venu) :
///
/// - **une paire est affichee** : la page neuve prend la place de celle qu'on **ne lit pas**.
///   Les deux cotes redeviennent des endroits, et la page qu'on lit ne change jamais de cote.
///   `cote` demande explicitement l'un ou l'autre, et l'emporte.
/// - **aucune paire affichee** : la page active reste d'un cote (a gauche) et la neuve va de
///   l'autre ; `cote` peut les inverser.
/// - `actif` absent, ou `nouveau` = `actif` : `None` (rien a placer).
pub fn placer_cote(
    paire: Option<(TabId, TabId)>,
    actif: Option<TabId>,
    nouveau: TabId,
    cote: Option<Cote>,
) -> Option<(TabId, TabId)> {
    let actif = actif?;
    if let Some((g, d)) = paire {
        if actif == g || actif == d {
            // Le cote vise : celui qu'on demande, sinon celui d'en face (celui qu'on ne lit pas).
            let vise = cote.unwrap_or(if actif == g { Cote::Droite } else { Cote::Gauche });
            let (mut nouveau_gauche, mut nouveau_droite) = match vise {
                Cote::Gauche => (nouveau, d),
                Cote::Droite => (g, nouveau),
            };
            // La page demandee etait deja de l'autre cote : c'est un echange, pas une paire
            // reduite a un seul onglet.
            if nouveau_gauche == nouveau_droite {
                nouveau_gauche = d;
                nouveau_droite = g;
            }
            return Some((nouveau_gauche, nouveau_droite));
        }
    }
    if nouveau == actif {
        return None;
    }
    Some(match cote {
        Some(Cote::Gauche) => (nouveau, actif),
        _ => (actif, nouveau),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_genre_d_un_element_se_dit_en_francais() {
        assert_eq!(genre_selecteur("ytd-rich-section-renderer:nth-of-type(2) div ytd-rich-shelf-renderer div div:nth-of-type(2)"), "Rayon");
        assert_eq!(genre_selecteur("ytd-rich-item-renderer:has(a[href^=\"/shorts\"])"), "Vignette");
        assert_eq!(genre_selecteur("#masthead-ad"), "Pub");
        assert_eq!(genre_selecteur("div.ad-container"), "Pub");
        assert_eq!(genre_selecteur("aside.colonne"), "Colonne");
        // « pub » en mot entier seulement
        assert_eq!(genre_de("div", "div.public-notes"), "Bloc");
        assert_eq!(genre_de("header", "header.site-header"), "En-tête");
    }

    #[test]
    fn une_regle_se_montre_seule_et_peut_se_limiter_a_une_page() {
        let r = RegleZap::nouvelle("youtube.com", "ytd-reel-shelf-renderer, #x", "Shorts");
        let css = r.css_indexe(4);
        assert!(css.starts_with("html:not([data-trame-montre~=\"4\"]) :is(ytd-reel-shelf-renderer, #x) {"), "{css}");
        assert!(css.contains("display: none !important"));
        let page = RegleZap { chemin: "/".into(), ..r.clone() };
        assert!(page.css_indexe(0).starts_with("html:not([data-trame-montre~=\"0\"])[data-trame-chemin=\"/\"] :is("));
        // un chemin dangereux est ignore (toute la page)
        let mauvais = RegleZap { chemin: "/\"] body {".into(), ..r.clone() };
        assert!(!mauvais.css_indexe(0).contains("data-trame-chemin"));
        // « garder » : la condition precede tout le selecteur compose
        let garder = RegleZap { action: "garder".into(), ..RegleZap::nouvelle("x.fr", "#lecteur", "") };
        assert!(garder.css_indexe(1).starts_with("html:not([data-trame-montre~=\"1\"]) body :not(:has(#lecteur))"));
        // un repere par titre passe par le script vivant
        let titre = RegleZap { titre: "Jeux intégrés".into(), ..r };
        assert!(titre.css_indexe(0).is_empty());
    }

    #[test]
    fn les_noms_figes_sont_remis_au_propre_une_fois() {
        let mut regles = vec![
            RegleZap::nouvelle("youtube.com", "ytd-rich-section-renderer:nth-of-type(2) div ytd-rich-shelf-renderer", "Skincare Time: Makeover ASMR"),
            RegleZap::nouvelle("youtube.com", "ytd-reel-shelf-renderer", "Etageres de Shorts"),
            RegleZap { paquet: "youtube-sans-shorts".into(), ..RegleZap::nouvelle("youtube.com", "a:nth-of-type(3)", "du paquet") },
        ];
        assert!(regles[0].fragile() && !regles[1].fragile());
        assert_eq!(revoir_noms_zap(&mut regles), 1);
        assert_eq!(regles[0].libelle, "Rayon en 2e position (contenait « Skincare Time: Makeover ASMR » lors du choix)");
        assert_eq!(regles[1].libelle, "Etageres de Shorts", "repere stable : nom garde");
        assert_eq!(regles[2].libelle, "du paquet", "regle d'un paquet : jamais touchee");
        // repere par titre : plus fragile
        let t = RegleZap { titre: "Jeux".into(), ..RegleZap::nouvelle("y", "a:nth-of-type(2)", "") };
        assert!(!t.fragile());
    }

    #[test]
    fn un_chemin_de_page_est_filtre() {
        assert_eq!(chemin_sur("/watch").as_deref(), Some("/watch"));
        assert_eq!(chemin_sur("/").as_deref(), Some("/"));
        assert!(chemin_sur("watch").is_none());
        assert!(chemin_sur("/a\"b").is_none());
        assert!(chemin_sur("/a]b").is_none());
    }

    /// Une session privee ne laisse rien sur le disque : c'est la regle, et elle se verifie ici
    /// plutot qu'en esperant qu'aucun chemin de code ne l'oublie.
    #[test]
    fn la_session_ecrite_ne_contient_aucun_onglet_prive() {
        let mut s = Session::default();
        s.fils.push(Fil::neuf(1, "Travail".into(), 1_000));
        s.fils.push(Fil::prive(2, 2_000));
        let mut public = Onglet::neuf(10, "https://a.fr/".into(), 1, Declencheur::Saisie, 1_000);
        public.fil = 1;
        let mut secret = Onglet::neuf(11, "https://banque.fr/".into(), 1, Declencheur::Saisie, 2_000);
        secret.fil = 2;
        s.onglets.push(public);
        s.onglets.push(secret);
        s.actif = Some(11); // l'onglet prive est celui qui est actif

        let propre = session_sans_prives(&s);
        assert_eq!(propre.fils.len(), 1, "le fil prive ne s'ecrit pas");
        assert!(propre.fils.iter().all(|f| !f.prive));
        assert_eq!(propre.onglets.len(), 1, "l'onglet prive ne s'ecrit pas");
        assert_eq!(propre.onglets[0].id, 10);
        assert_eq!(
            propre.actif,
            Some(10),
            "l'onglet actif retombe sur un onglet qui existe vraiment"
        );
        // La session en memoire n'est pas touchee : le privé reste utilisable jusqu'a la fermeture.
        assert_eq!(s.fils.len(), 2);
        assert_eq!(s.onglets.len(), 2);
    }

    #[test]
    fn une_session_sans_prive_est_rendue_telle_quelle() {
        let mut s = Session::default();
        s.fils.push(Fil::neuf(1, "Travail".into(), 1_000));
        let mut o = Onglet::neuf(10, "https://a.fr/".into(), 1, Declencheur::Saisie, 1_000);
        o.fil = 1;
        s.onglets.push(o);
        s.actif = Some(10);
        let propre = session_sans_prives(&s);
        assert_eq!(propre.fils.len(), 1);
        assert_eq!(propre.onglets.len(), 1);
        assert_eq!(propre.actif, Some(10));
    }

    /// Un cote a cote dont un cote etait prive est abandonne : au redemarrage, Trame
    /// chercherait un onglet absent et refuserait d'afficher.
    #[test]
    fn un_cote_a_cote_prive_ne_survit_pas() {
        let mut s = Session::default();
        s.fils.push(Fil::prive(2, 1_000));
        let mut a = Onglet::neuf(10, "https://a.fr/".into(), 1, Declencheur::Saisie, 1_000);
        a.fil = 0;
        let mut b = Onglet::neuf(11, "https://b.fr/".into(), 2, Declencheur::Saisie, 1_000);
        b.fil = 2;
        s.onglets.push(a);
        s.onglets.push(b);
        s.cote = Some((10, 11));
        let propre = session_sans_prives(&s);
        assert_eq!(propre.cote, None);
    }

    /// Le cœur de la 0.4.69 : dans un cote a cote AFFICHE, la page neuve prend la place de celle
    /// qu'on ne lit pas, donc la page lue ne change jamais de cote (constat de Clement : « la
    /// gauche ne se remplace jamais », et l'ancien calcul faisait sauter la page lue a gauche).
    #[test]
    fn la_page_neuve_prend_la_place_qu_on_ne_lit_pas() {
        // A gauche (1) : la neuve va a droite, la gauche ne bouge pas.
        assert_eq!(placer_cote(Some((1, 2)), Some(1), 3, None), Some((1, 3)));
        // A droite (2) : la neuve va a gauche, la page lue RESTE a droite (avant : (2, 3)).
        assert_eq!(placer_cote(Some((1, 2)), Some(2), 3, None), Some((3, 2)));
    }

    /// Le cote demande par l'interface l'emporte sur la regle par defaut.
    #[test]
    fn le_cote_demande_l_emporte() {
        assert_eq!(placer_cote(Some((1, 2)), Some(1), 3, Some(Cote::Gauche)), Some((3, 2)));
        assert_eq!(placer_cote(Some((1, 2)), Some(1), 3, Some(Cote::Droite)), Some((1, 3)));
        assert_eq!(placer_cote(None, Some(1), 3, Some(Cote::Gauche)), Some((3, 1)));
        assert_eq!(placer_cote(None, Some(1), 3, Some(Cote::Droite)), Some((1, 3)));
        // Sans paire affichee, la page active reste a gauche par defaut.
        assert_eq!(placer_cote(None, Some(1), 3, None), Some((1, 3)));
    }

    /// Une page deja affichee qu'on renvoie de l'autre cote : c'est un echange, jamais une paire
    /// reduite a un seul onglet (une paire (x, x) ne s'affiche pas).
    #[test]
    fn renvoyer_une_page_de_l_autre_cote_echange_les_deux() {
        assert_eq!(placer_cote(Some((1, 2)), Some(1), 2, Some(Cote::Gauche)), Some((2, 1)));
        assert_eq!(placer_cote(Some((1, 2)), Some(2), 1, Some(Cote::Droite)), Some((2, 1)));
        // Sans changement demande, rien ne bouge.
        assert_eq!(placer_cote(Some((1, 2)), Some(1), 1, Some(Cote::Gauche)), Some((1, 2)));
    }

    /// Sans onglet actif, ou avec la meme page des deux cotes, il n'y a rien a placer.
    #[test]
    fn sans_onglet_actif_rien_ne_se_place() {
        assert_eq!(placer_cote(Some((1, 2)), None, 3, None), None);
        assert_eq!(placer_cote(None, None, 3, Some(Cote::Gauche)), None);
        assert_eq!(placer_cote(None, Some(1), 1, None), None);
        assert_eq!(Cote::depuis(Some("gauche")), Some(Cote::Gauche));
        assert_eq!(Cote::depuis(Some("droite")), Some(Cote::Droite));
        assert_eq!(Cote::depuis(Some("au milieu")), None);
        assert_eq!(Cote::depuis(None), None);
    }

    #[test]
    fn les_reglages_de_sauvegarde_sont_bornes_et_pret_seulement_avec_un_dossier() {
        let mut r = Reglages::default();
        assert_eq!(r.sauvegarde_heures_bornees(), 24, "defaut : une fois par jour");
        assert_eq!(r.sauvegarde_garder_bornees(), 5);
        assert!(!r.sauvegarde_auto_prete(), "coupee par defaut");

        r.sauvegarde_auto = true;
        assert!(!r.sauvegarde_auto_prete(), "allumee sans dossier : rien ne part");
        r.dossier_sauvegardes = "   ".into();
        assert!(!r.sauvegarde_auto_prete(), "un dossier blanc ne compte pas");
        r.dossier_sauvegardes = "D:\\sauvegardes".into();
        assert!(r.sauvegarde_auto_prete());

        r.sauvegarde_heures = 0;
        assert_eq!(r.sauvegarde_heures_bornees(), 1, "zero heure martelerait le disque");
        r.sauvegarde_heures = 10_000;
        assert_eq!(r.sauvegarde_heures_bornees(), 168);
        r.sauvegarde_garder = 0;
        assert_eq!(r.sauvegarde_garder_bornees(), 1, "garder zero effacerait tout");
        r.sauvegarde_garder = 999;
        assert_eq!(r.sauvegarde_garder_bornees(), 50);
    }

    /// Deplacer un onglet DANS son fil change son ordre dans le rail, et rien d'autre.
    #[test]
    fn un_onglet_se_deplace_dans_son_fil() {
        let mut s = Session::default();
        for (id, fil) in [(1, 1), (2, 1), (3, 1)] {
            let mut o = Onglet::neuf(id, "https://a.fr/".into(), fil, Declencheur::Saisie, 1_000);
            o.fil = fil;
            s.onglets.push(o);
        }
        // Le troisieme passe devant le premier.
        assert!(deplacer_onglet(&mut s, 3, Some(1), None));
        let ordre: Vec<TabId> = s.onglets.iter().map(|o| o.id).collect();
        assert_eq!(ordre, vec![3, 1, 2]);
        // Le premier va a la fin du fil (aucune cible).
        assert!(deplacer_onglet(&mut s, 3, None, None));
        let ordre: Vec<TabId> = s.onglets.iter().map(|o| o.id).collect();
        assert_eq!(ordre, vec![1, 2, 3]);
        // Deposer devant soi-meme ne fait rien.
        assert!(!deplacer_onglet(&mut s, 2, Some(2), None));
        // Un onglet inconnu ne fait rien non plus.
        assert!(!deplacer_onglet(&mut s, 99, Some(1), None));
    }

    /// Et le deplacer dans un AUTRE fil le change de groupe a la position demandee.
    #[test]
    fn un_onglet_change_de_fil_a_la_position_demandee() {
        let mut s = Session::default();
        for (id, fil) in [(1, 1), (2, 1), (3, 2), (4, 2)] {
            let mut o = Onglet::neuf(id, "https://a.fr/".into(), fil, Declencheur::Saisie, 1_000);
            o.fil = fil;
            s.onglets.push(o);
        }
        // Le 2 (fil 1) rejoint le fil 2, devant le 4.
        assert!(deplacer_onglet(&mut s, 2, Some(4), Some(2)));
        let ordre: Vec<(TabId, ThreadId)> = s.onglets.iter().map(|o| (o.id, o.fil)).collect();
        assert_eq!(ordre, vec![(1, 1), (3, 2), (2, 2), (4, 2)]);
    }

    #[test]
    fn le_budget_s_adapte_a_la_memoire_libre_sans_depasser_le_plafond() {
        // Beaucoup de memoire libre : le plafond choisi s'applique.
        assert_eq!(budget_adapte(6, 3, 12_000.0), 6);
        // Juste au-dessus de la reserve : on peut ouvrir 1 onglet de plus (120 Mo de marge).
        assert_eq!(budget_adapte(6, 3, RESERVE_MEMOIRE_MO + 130.0), 4);
        // A la reserve exacte : on garde ce qui est ouvert, rien de plus.
        assert_eq!(budget_adapte(6, 4, RESERVE_MEMOIRE_MO), 4);
        // 300 Mo sous la reserve : 3 onglets a endormir (300 / 120 arrondi au-dessus).
        assert_eq!(budget_adapte(6, 6, RESERVE_MEMOIRE_MO - 300.0), 3);
        // Jamais sous 2, meme machine a genoux.
        assert_eq!(budget_adapte(6, 3, 200.0), 2);
        // Mesure absente ou absurde : le plafond, sans rien endormir par erreur.
        assert_eq!(budget_adapte(6, 6, 0.0), 6);
        assert_eq!(budget_adapte(6, 6, f64::NAN), 6);
    }

    #[test]
    fn un_fil_sans_cloison_se_relit_et_une_cloison_survit_au_disque() {
        // Session ecrite avant les cloisons : le champ manque, le fil est dans le profil principal.
        let ancien: Fil = serde_json::from_str(
            r#"{"id":3,"nom":"Home lab","auto_nom":false,"cree_le":1,"actif_le":2,"replie":false}"#,
        )
        .unwrap();
        assert_eq!(ancien.cloison, None);
        // Un fil non cloisonne n'ecrit pas le champ : les sessions restent lisibles par une
        // version precedente.
        assert!(!serde_json::to_string(&ancien).unwrap().contains("cloison"));

        let mut f = Fil::neuf(7, "Comptes".into(), 10);
        let mut c = Cloison::pour_fil(7);
        c.extensions.push("nngceckbapebfimnlniiiahkandclblb".into());
        f.cloison = Some(c.clone());
        let relu: Fil = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
        assert_eq!(relu.cloison, Some(c));
        assert_eq!(relu.cloison.unwrap().profil, "cloison-7");
    }

    #[test]
    fn ranger_un_fil_change_l_ordre_et_le_range_devant_le_fil_vise() {
        let mut s = Session::default();
        for id in [1, 2, 3] {
            s.fils.push(Fil::neuf(id, format!("Fil {id}"), 1_000 + id as u64));
        }
        let ordre = |s: &Session| s.fils.iter().map(|f| f.id).collect::<Vec<_>>();

        // Le dernier devant le premier, comme on glisse un groupe en haut du rail.
        assert!(s.deplacer_fil(3, Some(1)));
        assert_eq!(ordre(&s), vec![3, 1, 2]);
        // Vers le bas : `None` = en dernier.
        assert!(s.deplacer_fil(3, None));
        assert_eq!(ordre(&s), vec![1, 2, 3]);
        // Deposer sur sa propre place ne change rien et le dit.
        assert!(!s.deplacer_fil(1, Some(1)), "devant soi-meme : aucun changement");
        assert!(!s.deplacer_fil(1, Some(2)), "juste apres soi : aucun changement");
        assert_eq!(ordre(&s), vec![1, 2, 3]);
        // Un fil inconnu n'invente rien ; un `avant` disparu vaut « en dernier ».
        assert!(!s.deplacer_fil(99, Some(1)));
        assert!(s.deplacer_fil(1, Some(99)));
        assert_eq!(ordre(&s), vec![2, 3, 1]);

        // L'ordre vit dans la session : il survit a un redemarrage, et c'est la meme liste qui
        // ordonne le rail et les bandes de la trame.
        let relu: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(ordre(&relu), vec![2, 3, 1]);
    }

    #[test]
    fn le_budget_de_webviews_est_borne() {
        let borne = |b: u32| {
            let mut r = Reglages::default();
            r.budget = b;
            r.budget_borne()
        };
        assert_eq!(borne(0), 2, "un budget nul rendrait la navigation penible");
        assert_eq!(borne(1), 2);
        assert_eq!(borne(6), 6);
        assert_eq!(borne(99), 16, "au-dela, la veille ne sert plus a rien");
    }

    #[test]
    fn les_reglages_par_defaut_sont_ceux_annonces_a_l_utilisateur() {
        let r = Reglages::default();
        assert_eq!(r.moteur, crate::urls::MOTEUR_DEFAUT);
        assert!(r.barre_extensions);
        assert!(r.veille_auto);
        assert_eq!(r.budget, 6);
        assert!(r.extensions_etat.is_empty());
        assert!(r.extensions_desactivees.is_empty());
        assert!(r.extensions_epinglees.is_empty());
    }

    #[test]
    fn le_choix_d_activation_prime_sur_le_manifeste_et_survit_a_la_relecture() {
        // Le cas qui se perdait : « Nuit douce » est livree eteinte (`enabled_by_default:
        // false`). Allumee par l'utilisateur, elle doit rester allumee au demarrage suivant.
        let mut r = Reglages::default();
        r.memoriser_extension("nuit-douce", true);
        let relu: Reglages =
            serde_json::from_str(&serde_json::to_string(&r).unwrap()).expect("reglages relus");
        assert!(
            relu.extension_active("nuit-douce", false),
            "un choix explicite d'activation doit primer sur le defaut du manifeste"
        );

        // Et dans l'autre sens : coupee, elle le reste.
        let mut r = Reglages::default();
        r.memoriser_extension("temps-lecture", false);
        let relu: Reglages =
            serde_json::from_str(&serde_json::to_string(&r).unwrap()).expect("reglages relus");
        assert!(!relu.extension_active("temps-lecture", true));

        // Sans choix, c'est le manifeste qui decide.
        assert!(Reglages::default().extension_active("inconnue", true));
        assert!(!Reglages::default().extension_active("inconnue", false));
    }

    #[test]
    fn l_anti_pistage_stricte_passe_une_fois_en_equilibree() {
        // Profil d'avant la 0.4.104, en « stricte » (l'ancien defaut) : passe en equilibree.
        let mut r: Reglages = serde_json::from_str(r#"{"anti_pistage":"stricte"}"#).unwrap();
        assert_eq!(r.migrer_pistage(), Some(true));
        assert_eq!(r.anti_pistage, "equilibree");
        // Une seule fois : un « stricte » choisi ensuite reste, meme apres relecture du fichier.
        r.anti_pistage = "stricte".into();
        let mut relu: Reglages = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(relu.migrer_pistage(), None);
        assert_eq!(relu.anti_pistage, "stricte");
        // « Désactivée » n'est pas touchee, mais le drapeau est pose (a ecrire).
        let mut aucune: Reglages = serde_json::from_str(r#"{"anti_pistage":"aucune"}"#).unwrap();
        assert_eq!(aucune.migrer_pistage(), Some(false));
        assert_eq!(aucune.anti_pistage, "aucune");
        // Profil neuf ou fichier sans le champ : equilibree.
        assert_eq!(Reglages::default().anti_pistage, "equilibree");
        let mut neuf = Reglages::default();
        assert_eq!(neuf.migrer_pistage(), None);
        let sans: Reglages = serde_json::from_str("{}").unwrap();
        assert_eq!(sans.anti_pistage, "equilibree");
    }

    #[test]
    fn l_ancien_champ_des_extensions_coupees_est_repris_une_fois() {
        let mut r: Reglages = serde_json::from_str(r#"{"extensions_desactivees":["nuit-douce"]}"#)
            .expect("ancien fichier relu");
        assert_eq!(r.migrer_extensions(), 1);
        assert!(!r.extension_active("nuit-douce", true), "elle restait coupee");
        assert!(r.extensions_desactivees.is_empty(), "l'ancien champ est vide apres migration");
        let texte = serde_json::to_string(&r).unwrap();
        assert!(
            !texte.contains("extensions_desactivees"),
            "l'ancien champ ne doit plus etre ecrit : {texte}"
        );
        assert!(texte.contains("\"nuit-douce\":false"), "le choix doit etre ecrit : {texte}");
    }

    #[test]
    fn la_migration_n_ecrase_pas_un_choix_plus_recent() {
        let mut r: Reglages = serde_json::from_str(
            r#"{"extensions_etat":{"nuit-douce":true},"extensions_desactivees":["nuit-douce"]}"#,
        )
        .expect("reglages relus");
        assert_eq!(r.migrer_extensions(), 1);
        assert!(r.extension_active("nuit-douce", false), "le choix recent gagne");
    }

    #[test]
    fn le_libelle_priorise_le_titre_puis_la_page_interne_puis_l_url() {
        let mut o = Onglet::neuf(1, "https://exemple.fr/chemin/tres/long".into(), 1, Declencheur::Saisie, 0);
        o.titre = "Mon titre".into();
        assert_eq!(o.libelle(), "Mon titre");

        o.titre = "   ".into();
        // Une URL vide de titre affiche le domaine, jamais une chaine vide.
        assert!(!o.libelle().is_empty());

        let interne = Onglet::neuf(2, crate::urls::NOUVEL_ONGLET.into(), 1, Declencheur::Saisie, 0);
        assert_eq!(interne.libelle(), "Nouvel onglet");
        assert!(interne.interne());

        // Page `trame:` sans nom connu : libelle generique, pas l'URL brute.
        let inconnue = Onglet::neuf(3, "trame://localhost/inconnu.html".into(), 1, Declencheur::Saisie, 0);
        assert_eq!(inconnue.libelle(), "Page interne");
    }

    #[test]
    fn le_domaine_d_un_onglet_est_le_domaine_enregistrable() {
        let o = Onglet::neuf(1, "https://www.exemple.fr/a".into(), 1, Declencheur::Saisie, 0);
        assert_eq!(o.domaine(), "exemple.fr");
        // Une adresse IP n'a pas de domaine enregistrable : elle se represente elle-meme.
        let ip = Onglet::neuf(2, "http://192.0.2.5:8006/".into(), 1, Declencheur::Saisie, 0);
        assert_eq!(ip.domaine(), "192.0.2.5");
    }

    #[test]
    fn un_onglet_neuf_part_avec_une_vitalite_utilisable() {
        let o = Onglet::neuf(1, "https://a.fr/".into(), 1, Declencheur::Lien, 42);
        assert!((o.vitalite - 0.70).abs() < 1e-6);
        assert_eq!(o.cree_le, 42);
        assert_eq!(o.dernier_focus, 42);
        assert_eq!(o.nb_focus, 1);
        assert!(!o.ancre && !o.a_lire && !o.eveille && !o.chargement);
        assert_eq!(o.declencheur.libelle(), "lien");
    }

    #[test]
    fn une_ancienne_session_sans_les_nouveaux_champs_se_lit() {
        // Fichier ecrit par une version anterieure : seuls les champs obligatoires sont la.
        let texte = r#"{
            "onglets": [{"id": 4, "fil": 1, "cree_le": 99}],
            "fils": [{"id": 1, "cree_le": 99}]
        }"#;
        let session: Session = serde_json::from_str(texte).unwrap();
        assert_eq!(session.onglets.len(), 1);
        let o = &session.onglets[0];
        assert_eq!(o.url, "");
        assert_eq!(o.titre, "");
        assert_eq!(o.declencheur, Declencheur::Saisie, "valeur par defaut");
        assert!(!o.ancre);
        assert!(session.actif.is_none());
    }

    #[test]
    fn l_etat_d_execution_ne_se_persiste_pas() {
        let mut o = Onglet::neuf(1, "https://a.fr/".into(), 1, Declencheur::Lien, 0);
        o.eveille = true;
        o.chargement = true;
        let texte = serde_json::to_string(&o).unwrap();
        assert!(!texte.contains("eveille"));
        assert!(!texte.contains("chargement"));
        let relu: Onglet = serde_json::from_str(&texte).unwrap();
        assert!(!relu.eveille && !relu.chargement);
    }

    #[test]
    fn les_regles_de_masquage_par_defaut_sont_utilisables() {
        let regles = regles_par_defaut();
        assert!(regles.len() >= 3, "les Shorts de YouTube");
        for r in &regles {
            assert!(!r.selecteur.trim().is_empty(), "regle sans selecteur");
            assert!(r.actif, "une regle livree coupee ne servirait a rien");
            assert!(!r.libelle.trim().is_empty(), "une regle sans libelle est indechiffrable");
            assert!(r.css().ends_with("display: none !important; }"));
            // 0.4.105 : YouTube bloque la lecture quand ses emplacements de pub sont caches.
            assert!(
                !REGLES_PUB_RETIREES.iter().any(|(d, s)| r.domaine == *d && r.selecteur == *s),
                "regle de pub livree : {}",
                r.selecteur
            );
            assert!(!r.selecteur.contains("ad-") && !r.selecteur.contains("-ad"), "pub masquee : {}", r.selecteur);
        }
        assert!(regles.iter().any(|r| r.domaine == "youtube.com"));
    }

    #[test]
    fn la_pub_youtube_n_est_plus_bloquee_apres_le_passage_unique() {
        // Profil d'avant la 0.4.105 : les 9 regles de pub livrees allumees, une regle a soi,
        // saute-pub sans choix enregistre (donc allume).
        let mut regles = regles_par_defaut();
        for (d, s) in REGLES_PUB_RETIREES {
            regles.push(RegleZap::nouvelle(d, s, "pub"));
        }
        regles.push(RegleZap::nouvelle("exemple.fr", ".bandeau", "a moi"));
        let mut r: Reglages = serde_json::from_str("{}").unwrap();
        assert!(r.extension_active("saute-pub", true));

        assert_eq!(r.migrer_pub_youtube(), Some(true), "le saute-pub etait allume");
        assert!(!r.extension_active("saute-pub", true), "coupe, choix enregistre");
        assert_eq!(couper_regles_pub(&mut regles), 9);
        assert_eq!(regles.iter().filter(|g| g.actif).count(), regles_par_defaut().len() + 1, "Shorts et regle a soi gardees");
        assert_eq!(regles.len(), regles_par_defaut().len() + 10, "rien n'est supprime");

        // Une seule fois : ce qui est rallume ensuite le reste, meme apres relecture.
        r.memoriser_extension("saute-pub", true);
        let mut relu: Reglages = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(relu.migrer_pub_youtube(), None);
        assert!(relu.extension_active("saute-pub", false));

        // Profil neuf : rien a faire.
        assert_eq!(Reglages::default().migrer_pub_youtube(), None);
        // Saute-pub deja coupe par choix : dit tel quel.
        let mut coupe: Reglages = serde_json::from_str(r#"{"extensions_etat":{"saute-pub":false}}"#).unwrap();
        assert_eq!(coupe.migrer_pub_youtube(), Some(false));
    }

    #[test]
    fn le_paquet_youtube_sans_shorts_s_installe_une_fois_sans_doublon() {
        let mut regles = regles_par_defaut();
        let avant = regles.len();
        let (ajoutees, traites) = installer_paquets_zap(&mut regles, &[]);
        assert_eq!(traites, vec!["anime-sama-sans-pub", "youtube-sans-pub", "youtube-sans-shorts"]);
        // « YouTube sans pub » arrive ETEINT (choix de Clement, 2026-12-07) ; les autres allumés.
        assert!(regles.iter().filter(|r| r.paquet == "youtube-sans-pub").all(|r| !r.actif));
        assert!(regles.iter().filter(|r| r.paquet == "anime-sama-sans-pub").all(|r| r.actif));
        // Un profil d'avant 0.4.105 (règles de pub coupées) : rattachées au paquet, toujours coupées.
        let mut ancien = vec![RegleZap { actif: false, ..RegleZap::nouvelle("youtube.com", "#masthead-ad", "pub") }];
        installer_paquets_zap(&mut ancien, &[]);
        let tete = ancien.iter().find(|r| r.selecteur == "#masthead-ad").unwrap();
        assert!(tete.paquet == "youtube-sans-pub" && !tete.actif);
        assert_eq!(ancien.iter().filter(|r| r.selecteur == "#masthead-ad").count(), 1);
        // Deux regles du paquet existaient deja a l'identique : rattachees, pas dupliquees.
        assert_eq!(regles.len(), avant + ajoutees);
        for p in paquets_zap() {
            let du_paquet = regles.iter().filter(|r| r.paquet == p.id).count();
            assert_eq!(du_paquet, p.regles.len(), "{}", p.id);
        }
        // Deja propose : rien ne bouge (une regle supprimee ne revient pas).
        let (encore, rien) = installer_paquets_zap(&mut regles, &traites);
        assert_eq!((encore, rien.len()), (0, 0));
    }

    #[test]
    fn les_regles_des_paquets_sont_sures_et_la_regle_de_texte_n_a_pas_de_css() {
        for p in paquets_zap() {
            for r in &p.regles {
                assert_eq!(r.selecteur_sur(), r.selecteur, "{} serait abime par le nettoyage", r.selecteur);
                assert!(!r.libelle.is_empty());
                if r.texte.is_empty() {
                    assert!(r.css().ends_with("display: none !important; }"));
                } else {
                    assert!(r.css().is_empty(), "une condition de texte ne passe pas en CSS");
                }
            }
        }
    }

    #[test]
    fn chaque_action_produit_son_css() {
        let avec = |action: &str, valeur: &str, sel: &str| RegleZap {
            action: action.into(),
            valeur: valeur.into(),
            ..RegleZap::nouvelle("a.fr", sel, "")
        };
        assert!(avec("", "", "div.x").css().contains("display: none"));
        assert!(avec("elargir", "", "div.x").css().contains("max-width: none"));
        assert!(avec("replier", "", "div.x").css().starts_with("div.x:not([data-trame-deplie])"));
        assert_eq!(
            avec("garder", "", "main").css(),
            "body :not(:has(main)):not(main):not(main *) { display: none !important; }"
        );
        // `:has` ne s'imbrique pas : « garder » refuse un selecteur qui en contient deja un.
        assert!(avec("garder", "", "div:has(a)").css().is_empty());
        // Le texte reecrit passe par le script, pas par le CSS.
        assert!(avec("texte", "Bonjour", "h1").css().is_empty());
        assert_eq!(avec("style", "font-size: 1.25em", "p").css(), "p { font-size: 1.25em !important; }");
        assert!(avec("inconnue", "", "p").css().is_empty());
        assert_eq!(avec("replier", "", "p").nom_action(), "replié");
    }

    #[test]
    fn un_domaine_saisi_est_ramene_a_la_forme_des_regles() {
        assert_eq!(domaine_saisi("https://www.youtube-nocookie.com/embed/x").as_deref(), Some("youtube-nocookie.com"));
        assert_eq!(domaine_saisi("  Exemple.FR ").as_deref(), Some("exemple.fr"));
        assert_eq!(domaine_saisi("localhost:8080"), None, "il faut un point");
        assert_eq!(domaine_saisi("a b.fr"), None);
        assert_eq!(domaine_saisi("<script>.fr"), None);
    }

    #[test]
    fn copier_les_regles_d_un_site_vers_un_autre_sans_doublon() {
        let mut regles = vec![
            RegleZap { paquet: "p".into(), vu_le: 5, ..RegleZap::nouvelle("a.fr", "div.x", "x") },
            RegleZap { action: "elargir".into(), ..RegleZap::nouvelle("a.fr", "main", "") },
            RegleZap::nouvelle("b.fr", "div.x", "deja la"),
        ];
        assert_eq!(copier_regles_zap(&mut regles, "a.fr", "b.fr"), 1, "div.x existait deja sur b.fr");
        let copie = regles.last().unwrap();
        assert_eq!((copie.domaine.as_str(), copie.action.as_str()), ("b.fr", "elargir"));
        assert_eq!(copier_regles_zap(&mut regles, "a.fr", "b.fr"), 0, "une seconde copie n'ajoute rien");
        let mut regles2 = vec![RegleZap { paquet: "p".into(), vu_le: 5, ..RegleZap::nouvelle("a.fr", "div.x", "") }];
        copier_regles_zap(&mut regles2, "a.fr", "c.fr");
        assert!(regles2[1].paquet.is_empty() && regles2[1].vu_le == 0, "une copie n'appartient a aucun paquet");
    }

    #[test]
    fn importer_des_regles_les_controle() {
        let texte = r#"[
            {"domaine":"https://www.a.fr/x","selecteur":"div.x","action":"bas"},
            {"selecteur":"h1","action":"texte","valeur":"Bonjour"},
            {"domaine":"a.fr","selecteur":"p","action":"pirater"},
            {"domaine":"a.fr","selecteur":"  "},
            {"domaine":"pas un domaine","selecteur":"p"}
        ]"#;
        let r = regles_importees(texte, "courant.fr").unwrap();
        assert_eq!(r.len(), 2, "action inconnue, selecteur vide et domaine invalide sont ecartes");
        assert_eq!((r[0].domaine.as_str(), r[0].action.as_str()), ("a.fr", "bas"));
        assert_eq!(r[1].domaine, "courant.fr", "sans domaine : le site affiche");
        assert!(r[1].actif, "actif par defaut");
        assert!(regles_importees("pas du json", "x.fr").is_err());
        assert!(regles_importees("[]", "x.fr").is_err());
        let un = regles_importees(r#"{"domaine":"a.fr","selecteur":"div"}"#, "x.fr").unwrap();
        assert_eq!(un.len(), 1, "un objet seul est accepte");
    }

    #[test]
    fn un_style_ne_laisse_passer_que_de_l_apparence() {
        assert_eq!(style_sur("color: #60a5fa"), "color: #60a5fa !important");
        assert_eq!(style_sur("opacity: .45; font-weight: 700"), "opacity: .45 !important; font-weight: 700 !important");
        // Hors liste, chargement distant, sortie du bloc, contenu genere : refuses.
        assert_eq!(style_sur("position: fixed"), "");
        assert_eq!(style_sur("background-color: url(https://x)"), "");
        assert_eq!(style_sur("color: red} body {display:none"), "");
        assert_eq!(style_sur("content: 'x'"), "");
        assert_eq!(style_sur("color: red</style><script>"), "");
    }

    #[test]
    fn une_ancienne_regle_sans_les_nouveaux_champs_se_relit() {
        let r: RegleZap = serde_json::from_str(r#"{"domaine":"a.fr","selecteur":"div.x","libelle":"","actif":true}"#).unwrap();
        assert!(r.texte.is_empty() && r.paquet.is_empty() && r.vu_le == 0);
        // Et une regle neuve ne grossit pas zap.json de champs vides.
        let ecrit = serde_json::to_string(&RegleZap::nouvelle("a.fr", "div.x", "")).unwrap();
        assert!(!ecrit.contains("texte") && !ecrit.contains("paquet") && !ecrit.contains("vu_le"));
    }

    #[test]
    fn une_accolade_dans_un_selecteur_ne_casse_pas_le_css() {
        // Sans nettoyage, le bloc se referme au milieu et TOUTES les regles suivantes sautent.
        let r = RegleZap::nouvelle("exemple.fr", "div.ad} body { background: red", "");
        let css = r.css();
        assert_eq!(css.matches('{').count(), 1);
        assert_eq!(css.matches('}').count(), 1);
        assert_eq!(css, "div.ad { display: none !important; }");
    }

    #[test]
    fn un_selecteur_avec_une_balise_ne_peut_pas_fermer_le_style() {
        // Le CSS est injecte entre `<style>` et `</style>` : une balise dans le selecteur
        // sortirait du document.
        let r = RegleZap::nouvelle("", "div</style><script>alert(1)</script>", "");
        let css = r.css();
        assert!(!css.contains('<'), "{css}");
        assert!(!css.contains('>'), "{css}");
        assert_eq!(css.matches('{').count(), 1);
    }

    #[test]
    fn un_selecteur_vide_ne_produit_aucun_css() {
        let r = RegleZap::nouvelle("", "   ", "");
        assert!(r.css().is_empty());
    }

    #[test]
    fn une_capsule_fait_un_aller_retour_json() {
        let capsule = Capsule {
            version: 1,
            nom: "Lecture".into(),
            cree_le: 7,
            onglets: vec![OngletCapsule {
                url: "https://a.fr/".into(),
                titre: "A".into(),
                defilement: 0.25,
                a_lire: true,
                vitalite: 0.5,
            }],
        };
        let texte = serde_json::to_string(&capsule).unwrap();
        let relue: Capsule = serde_json::from_str(&texte).unwrap();
        assert_eq!(relue.nom, "Lecture");
        assert_eq!(relue.onglets.len(), 1);
        assert!(relue.onglets[0].a_lire);
    }

    #[test]
    fn un_manifeste_minimal_prend_les_valeurs_par_defaut() {
        let m: Manifeste = serde_json::from_str(r#"{"name":"Demo"}"#).unwrap();
        assert_eq!(m.name, "Demo");
        assert_eq!(m.run_at, "document_end");
        assert!(m.enabled_by_default, "livree active par defaut");
        assert!(m.matches.is_empty());
        // Une extension qui touche a l'apparence peut se livrer coupee.
        let coupee: Manifeste = serde_json::from_str(
            r#"{"name":"Nuit","enabled_by_default":false,"css":["a.css"]}"#,
        )
        .unwrap();
        assert!(!coupee.enabled_by_default);
        assert_eq!(coupee.css, vec!["a.css".to_string()]);
        // Un manifeste sans nom est refuse : une extension sans nom est inutilisable.
        assert!(serde_json::from_str::<Manifeste>(r#"{"version":"1"}"#).is_err());
    }
}
