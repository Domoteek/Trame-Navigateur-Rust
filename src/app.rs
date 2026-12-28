//! Coeur de Trame : l'etat, les surfaces, les commandes.
//!
//! Trois surfaces d'interface (chacune sa webview enfant) :
//!   - `rail`  : le rail des fils et des onglets, pleine hauteur, a gauche ;
//!   - `barre` : la Couture et les commandes, en haut a droite ;
//!   - `vue`   : la trame tissee, creee a la demande, dans la zone de contenu.
//!
//! Le contenu des onglets occupe la zone restante. Le menu des extensions, les resultats de
//! la Couture et la fenetre d'une extension se posent PAR-DESSUS la page : `WS_CLIPSIBLINGS`,
//! ordre d'empilement et region de fenetre (`fenetres.rs`, `App::superposer`).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;
use tao::window::Window;
use wry::{NewWindowResponse, WebView, WebViewBuilder};

use crate::extensions;
use crate::extensions_chrome;
use crate::installation;
use crate::ressources;
use crate::log::maintenant_ms;
use crate::model::*;
use crate::profile::Profil;
use crate::protocol;
use crate::shell::{self, Geometrie};
use crate::{alerte, info, probe, search, urls, vitality, weave};

/// Hauteur logique du panneau de la Couture quand il est ouvert.
pub const HAUTEUR_PANNEAU: f64 = 420.0;
/// Page de reglages interne.
pub const PAGE_REGLAGES: &str = "trame://localhost/reglages.html";
pub const PAGE_TELECHARGEMENTS: &str = "trame://localhost/telechargements.html";
/// Ce qui a change, version par version (`app/nouveautes.rs`).
pub const PAGE_HISTORIQUE: &str = "trame://localhost/historique.html";
pub const PAGE_NOUVEAUTES: &str = "trame://localhost/nouveautes.html";
/// Page qui explique qu'aucun tunnel (VPN) n'est monté alors qu'il est exigé.
pub const PAGE_TUNNEL: &str = "trame://localhost/tunnel.html";

/// Quelle surface a envoye un message.
#[derive(Clone, Copy, Debug)]
pub enum Source {
    Rail,
    Barre,
    Vue,
    Zap,
    /// L'apercu flottant du coup d'oeil : une page web quelconque, donc aussi peu de droits
    /// qu'un onglet distant (voir `traiter_ipc`).
    Apercu,
    Onglet(TabId),
}

/// Ce que « Annuler la dernière » du zappeur sait defaire, dans l'ordre de la session. Une regle
/// est retrouvee par ce qui la definit (pas par son index, qui bouge quand on en supprime une).
#[derive(Clone, Debug)]
pub enum RetourZap {
    /// Une regle ajoutee : on la retire.
    Ajout(CleRegleZap),
    /// Une regle allumee ou coupee : on lui rend son etat d'avant.
    Bascule(CleRegleZap, bool),
    /// Un prereglage allume ou coupe : chaque regle reprend son etat d'avant.
    Paquet(String, Vec<(CleRegleZap, bool)>),
}

/// Ce qui identifie une regle du zappeur : site, repere, condition, titre, action.
#[derive(Clone, Debug, PartialEq)]
pub struct CleRegleZap(String, String, String, String, String);

impl CleRegleZap {
    fn de(r: &RegleZap) -> Self {
        CleRegleZap(r.domaine.clone(), r.selecteur.clone(), r.texte.clone(), r.titre.clone(), r.action.clone())
    }
}

#[derive(Debug)]
pub enum UserEvent {
    Ipc {
        source: Source,
        corps: String,
        /// Adresse du document qui a envoye le message (donnee par WebView2, pas par la page).
        origine: String,
    },
    /// Une question d'un client MCP (lecture seule) : `repondre` sert a rendre la reponse au
    /// fil d'ecoute, qui attend dessus (voir `mcp::Pont`).
    Mcp {
        demande: crate::mcp::Requete,
        repondre: std::sync::mpsc::Sender<crate::mcp::Reponse>,
    },
    /// Le moteur a rendu le texte d'un onglet demande par `trame_texte` : `id` dit laquelle.
    McpTexte {
        id: u64,
        brut: String,
    },
    /// Les pages quittees, a cacher pour de bon une fois la nouvelle affichee (voir montrer_seul).
    CacherDiffere(Vec<TabId>),
    /// Le processus principal de WebView2 s'est arrete (`moteur_perdu`) : plus aucune page.
    MoteurArrete { code: i32 },
    /// Trame a renonce a relancer le moteur, et la boite de Windows qui le dit est fermee.
    MoteurAbandon,
    Tick,
    /// Mesure reelle de l'arbre de processus (fil de mesure, toutes les 4 s).
    Memoire(probe::Mesure),
    Titre {
        onglet: TabId,
        titre: String,
    },
    Chargement {
        onglet: TabId,
        termine: bool,
        url: String,
    },
    Icone {
        onglet: TabId,
        url: String,
    },
    /// La page entre (`actif`) ou sort du plein ecran.
    PleinEcran {
        onglet: TabId,
        actif: bool,
    },
    /// L'image de l'icone d'un onglet, lue par WebView2 (`data:image/png;base64,…`).
    IconeImage {
        onglet: TabId,
        donnees: String,
        /// Couleur dominante de l'image (`teinte::couleur_dominante`), pour la teinte dynamique.
        couleur: Option<String>,
    },
    /// Vignette d'un element choisi au zappeur (`moteur_ext::capturer_zone`), `None` si ratee.
    ZapApercu {
        cle: u64,
        octets: Option<Vec<u8>>,
    },
    /// Bilan de « Effacer les cookies de ce site » (`moteur_ext::effacer_cookies_site`).
    CookiesEffaces {
        onglet: TabId,
        site: String,
        nombre: usize,
        erreur: Option<String>,
    },
    NouvelleFenetre {
        onglet: TabId,
        url: String,
    },
    /// Un onglet EPINGLE a voulu quitter son site (lien suivi dedans) : la navigation a ete
    /// refusee, l'adresse part dans un onglet normal et la tuile garde son site (2026-12-13).
    EpingleHorsSite {
        onglet: TabId,
        url: String,
    },
    /// Trame est-il le navigateur par defaut de Windows ? (lu en arriere-plan)
    ParDefaut(bool),
    /// L'apercu a navigue (lien suivi dedans) : son adresse courante.
    ApercuAdresse(String),
    /// Reponse du moteur a une demande de mise en pause d'un onglet cache.
    PauseOnglet { onglet: TabId, faite: bool },
    /// Releve des images de l'onglet affiche (`app/images.rs`).
    ImagesRelevees { onglet: TabId, essai: u8, json: String },
    /// Un document a ete demande par l'envoi d'un formulaire (POST) : le recharger renverrait tout.
    DocumentEnvoye { onglet: TabId, adresse: String },
    /// Une navigation a ete refusee pour etre relancee sans ses parametres de pistage.
    AdresseNettoyee {
        onglet: TabId,
        origine: String,
        propre: String,
    },
    /// Une requete a ete refusee par le blocage d'une extension (`bloquer`).
    AdresseBloquee { onglet: TabId, adresse: String },
    /// Une navigation vers une adresse interne de Chromium a ete refusee.
    NavigationRefusee(String),
    /// Une navigation vers un site a été refusée parce qu'aucun tunnel n'est monté alors que le
    /// portier l'exige (voir `App::verifier_tunnel`). `onglet` : l'onglet qui a tenté d'ouvrir, pour
    /// lui montrer la page du tunnel au lieu de le laisser noir.
    TunnelBloque { onglet: Option<TabId>, url: String },
    /// Un telechargement commence (destination choisie, suivi branche).
    TelechargementDebut {
        onglet: TabId,
        telechargement: crate::telechargements::Telechargement,
    },
    /// Un telechargement termine a un jumeau identique deja present (`doublons.rs`, hors du fil
    /// principal) : `de` est ce jumeau.
    Doublon { id: u64, de: String },
    /// Le moteur signale un changement d'etat d'un telechargement.
    TelechargementEtat {
        id: u64,
        termine: bool,
        interrompu: bool,
        reprenable: bool,
        raison: i32,
        recu: u64,
    },
    /// Un telechargement s'est termine (reussi ou non).
    Telechargement {
        url: String,
        chemin: Option<String>,
        reussi: bool,
    },
    Log(String),
    /// Une installation d'extension (fil annexe) est terminee.
    Installation {
        libelle: String,
        issue: installation::Issue,
    },
    /// Le moteur de WebView2 a repondu a une operation sur une extension.
    MoteurBilan(crate::moteur_ext::Bilan),
    /// Ce que le moteur de WebView2 a reellement charge.
    MoteurListe(Vec<crate::moteur_ext::Chargee>),
    /// La fiche produit a repondu : une version plus recente est-elle annoncee ?
    Maj(Option<crate::maj::Nouveaute>),
    /// Les notes des versions, lues sur GitHub (`None` : injoignable), page « Nouveautés ».
    Nouveautes(Option<Vec<crate::nouveautes::Version>>),
    /// Taille du contenu de la fenetre d'extension ouverte (pixels CSS).
    TaillePopup { largeur: f64, hauteur: f64 },
    /// Texte d'une page lue (memoire de lecture), rendu par le script de lecture.
    Lecture { onglet: TabId, url: String, valeur: String },
    /// Pages retrouvees dans la memoire de lecture (fil de recherche).
    LecturesTrouvees { rid: u64, items: Value },
    /// La page d'un guet a fini de charger dans la sentinelle.
    GuetCharge { id: u64 },
    /// Texte lu pour un guet (`None` : element introuvable).
    GuetLu { id: u64, texte: Option<String> },
    /// Script a executer dans une surface (reponse d'un travail fait en arriere-plan).
    Script { source: Source, js: String },
    /// Un element vient d'etre designe pour un nouveau guet.
    GuetPose { onglet: TabId, selecteur: String, texte: Option<String> },
    /// Le profil d'une cloison a ete aligne sur ses extensions voulues.
    CloisonAlignee {
        profil: String,
        ajoutees: usize,
        retirees: usize,
    },
    /// Une sauvegarde, une restauration ou un echange de favoris (fil annexe) est terminee.
    Sauvegarde(crate::sauvegarde::Issue),
    /// Le setup d'une mise a jour est descendu : sa signature reste a verifier avant de le lancer.
    MajTelechargee {
        chemin: PathBuf,
        version: String,
    },
}

/// Ce qu'on demande au moteur d'extensions de WebView2, a chaud.
#[derive(Debug, Clone, Copy)]
enum OperationMoteur {
    /// Charger (ou recharger, apres une mise a jour) le dossier de l'extension.
    Charger,
    Allumer,
    Eteindre,
    Retirer,
}

pub struct App {
    window: Window,
    /// Onglet dont une video occupe toute la fenetre (rail et barre caches), et si c'est Trame
    /// qui a passe la fenetre en plein ecran Windows (mode `ecran`) : il l'en sortira a la fin.
    plein_ecran: Option<TabId>,
    /// Dernier onglet dont on a QUITTÉ le plein écran, et quand. Le moteur peut signaler « plein
    /// écran » juste avant de traiter la sortie (il relit la valeur au lieu de l'événement), ce qui
    /// faisait rentrer dans le plein écran qu'on venait de quitter — la fenêtre sautait (constat de
    /// Clément, 2026-11-27).
    plein_ecran_quitte: Option<(TabId, u64)>,
    /// Plein écran écarté par la garde ci-dessus, à relire au moteur à l'heure dite : si la page
    /// y est toujours, c'était un vrai clic (re-entrée rapide) et on y entre. Sans cette relecture,
    /// la vidéo restait en plein écran DANS la zone de contenu, et il fallait recliquer.
    plein_ecran_a_revoir: Option<(TabId, u64)>,
    fenetre_basculee: bool,
    profil: Profil,
    proxy: EventLoopProxy<UserEvent>,

    session: Session,
    actif: Option<TabId>,
    rail_replie: bool,
    vue_trame: bool,
    panneau_ouvert: bool,
    /// Numero de la derniere ouverture du panneau demandee par la barre (`ui/chrome-barre.js`).
    panneau_numero: u64,
    /// Hauteur demandee par l'interface quand le panneau est ouvert (elle epouse son contenu).
    panneau_hauteur: f64,
    /// Colonne du menu des extensions dans la barre (x, largeur, en pixels logiques), quand
    /// c'est lui qui est ouvert : la barre est decoupee a cette colonne, la page reste visible
    /// et cliquable autour. `None` : le panneau prend toute la largeur (resultats de la Couture).
    /// Troisieme champ : haut de la colonne quand elle ne part pas de la ligne du haut (menu
    /// d'un onglet ouvert par clic droit, pose a la hauteur de l'onglet), 0 sinon.
    panneau_zone: Option<(f64, f64, f64)>,
    /// Taille de la fenetre d'extension ouverte (pixels logiques) : le panneau epouse son
    /// contenu, comme dans Chrome, au lieu de couvrir toute la hauteur de la page.
    popup_taille: Option<(f64, f64)>,
    /// Ombres portees du menu (barre agrandie) et de la fenetre d'extension (`ombre.rs`).
    ombre_menu: Option<crate::ombre::Ombre>,
    menu_sonde_fait: bool,
    apercu_sonde_fait: bool,
    sonde_js_faite: bool,
    ombre_popup: Option<crate::ombre::Ombre>,

    rail: Option<WebView>,
    barre: Option<WebView>,
    vue: Option<WebView>,
    zap: Option<WebView>,
    webviews: std::collections::HashMap<TabId, WebView>,

    /// Regles de masquage (le « zappeur ») et etat du panneau de droite.
    zap_regles: Vec<RegleZap>,
    /// Ce que chaque regle attrape dans chaque onglet (index de regle, nombre d'elements),
    /// remonte par le script vivant du zappeur.
    zap_comptes: std::collections::HashMap<TabId, Vec<(usize, u32)>>,
    /// Regles ajoutees pendant cette session, dans l'ordre (domaine, selecteur, action, texte) :
    /// le bouton « Annuler » retire la derniere.
    zap_ajouts: Vec<RetourZap>,
    /// Choix du zappeur en attente de leur vignette (cle de capture -> regle a poser, index a
    /// remplacer pour « Rechoisir »). La regle n'est appliquee qu'apres la capture : sinon la
    /// vignette montrerait l'element deja cache.
    zap_captures: std::collections::HashMap<u64, (RegleZap, Option<usize>)>,
    zap_capture_suivante: u64,
    /// Onglets qui jouent du son en ce moment (releve chaque seconde) : haut-parleur dans le rail.
    sonores: std::collections::HashSet<TabId>,
    /// Onglets dont l'utilisateur a coupe le son. Garde a travers la veille : un onglet reveille
    /// reste muet.
    muets: std::collections::HashSet<TabId>,
    /// Liste des telechargements (la plus recente a la fin), gardee dans `telechargements.json`.
    telechargements: Vec<crate::telechargements::Telechargement>,
    /// Dossier ou vont les telechargements, partage avec les gestionnaires du moteur.
    dossier_dl: std::rc::Rc<std::cell::RefCell<PathBuf>>,
    /// Telechargements dont l'onglet n'avait aucune page : l'onglet se referme des que le fichier
    /// coule (id du telechargement -> onglet). Le refermer des le `DownloadStarting` annulait le
    /// telechargement (mesure du 2026-11-26 : 0 octet recu).
    onglets_du_telechargement: std::collections::HashMap<u64, TabId>,
    /// Un etat attend d'etre envoye aux surfaces (voir pousser_etat / ider_etat).
    etat_a_envoyer: bool,
    /// Dernier envoi reel de l'etat : au plus un par image (16 ms).
    dernier_envoi_etat: std::time::Instant,
    /// Un « Installer » a lance le telechargement : on enchaine sur l'installation des qu'il est
    /// complet, sans redemander un second clic.
    maj_a_installer: bool,
    /// Version plus recente annoncee par la fiche produit, si elle a ete lue.
    maj: Option<crate::maj::Nouveaute>,
    zap_ouvert: bool,
    /// Onglet où l'on choisit un élément (à masquer ou à guetter) : tant que dure le choix, la
    /// page se rétrécit à gauche du volet, sinon ce qu'il couvre ne se choisit pas (constat de
    /// Clément, 2026-12-09). Fini par `zapChoixFini` (choix fait, ou Échap).
    choix_zap: Option<TabId>,
    /// La fin du choix est arrivée pendant la capture de la vignette : appliquée à son retour.
    choix_zap_fini: bool,
    /// Ce que montre le panneau de droite : le zappeur, ou la popup d'une extension epinglee.
    panneau_extension: Option<String>,
    /// Popup a ouvrir au premier battement (sonde `TRAME_PANNEAU`, jamais utilisee en usage courant).
    panneau_demande: Option<String>,
    /// Adresse a naviguer au premier battement (sonde `TRAME_NAV`, diagnostic seulement).
    nav_demandee: Option<String>,
    /// Facteur de zoom a appliquer au premier battement (sonde `TRAME_ZOOM`, diagnostic).
    zoom_demande: Option<f64>,
    /// Fichier `.crx` a installer au premier battement (sonde `TRAME_CRX`, diagnostic).
    crx_demande: Option<String>,
    /// Identifiant d'extension a installer depuis le magasin (sonde `TRAME_EXT`, diagnostic).
    ext_demande: Option<String>,
    /// Extension Trame a allumer ou couper au premier battement, et dans quel sens
    /// (sonde `TRAME_EXT_ETAT`, diagnostic : verifier qu'un choix se memorise vraiment).
    ext_etat_demande: Option<(String, bool)>,
    /// Facteur de zoom par onglet (1.0 = taille normale). Non persiste : c'est un confort de
    /// lecture, pas un fait de profil.
    zooms: std::collections::HashMap<TabId, f64>,
    /// Onglets dont le zoom a ete choisi a la main, et sur quel site (rempli a la mesure
    /// suivante) : plus d'ajustement automatique sur ce site (`app/ajuster.rs`).
    zoom_manuel: std::collections::HashMap<TabId, Option<String>>,
    /// Onglets dezoomes automatiquement pour tenir en largeur (`app/ajuster.rs`).
    ajustements: std::collections::HashMap<TabId, ajuster::Ajustement>,
    /// Extensions trouvees dans Chrome/Edge lors du dernier scan (import possible).
    chrome_disponibles: Vec<Value>,

    extensions: Vec<Extension>,
    historique: Vec<EntreeHistorique>,
    /// Derniere visite notee par onglet (adresse, date), voir `app/historique.rs`.
    derniere_visite: std::collections::HashMap<TabId, (String, u64)>,
    ext_storage: Value,
    reglages: Reglages,
    /// Accélération matérielle du moteur, figée à la PREMIÈRE webview de la session : les
    /// arguments valent pour tout l'environnement WebView2, une webview créée ensuite avec
    /// d'autres arguments échouerait. Un changement du réglage ne vaut qu'au redémarrage.
    acceleration_moteur: Option<bool>,
    /// Ce que « Réparer Trame » a fait et n'a pas touché, montré sous le bouton.
    compte_rendu_reparation: Option<String>,
    /// « Ranger par site » qu'on peut encore défaire : (moment, fils d'avant, fil de chaque onglet
    /// d'avant). Le rail propose « Défaire » 30 s ; l'hôte accepte jusqu'à 60 s.
    defaire_site: Option<DefaireSite>,
    /// Restauration lue, en attente de confirmation : ce que l'archive propose à la carte.
    restauration_choix: Option<crate::sauvegarde::Choix>,
    /// Dossier des extensions Chrome (decompressees) chargees par WebView2.
    extensions_chrome: PathBuf,
    /// Le chemin n'est transmis qu'a la PREMIERE webview creee : les extensions sont
    /// installees au niveau du profil, les redonner a chaque webview les reinstallerait.
    extensions_chrome_amorcees: bool,
    /// Ce que le moteur a charge (identifiant -> allumee). `None` tant qu'il n'a pas repondu.
    moteur_extensions: Option<std::collections::HashMap<String, bool>>,
    moteur_interroge: bool,
    /// Sonde `TRAME_EXT_CHROME=<id>` (diagnostic) : eteint puis rallume cette extension Chrome
    /// a chaud, pour prouver que les deux sens marchent sans redemarrage. Etape 0, 1, 2.
    sonde_chrome: Option<(String, u8)>,
    /// Depuis quand chaque onglet reveille est cache (ms), et lesquels sont en memoire basse.
    cache_depuis: std::collections::HashMap<TabId, u64>,
    en_memoire_basse: std::collections::HashSet<TabId>,
    /// Onglets dont une video flotte dans la fenetre d'incrustation de Chromium (« Vidéo seule »,
    /// Alt+P), annonces par `ui/incrustation.js`. Traites comme affiches : jamais endormis, jamais
    /// en memoire basse ni en pause — sinon la petite fenetre disparaissait apres quelques minutes
    /// passees sur un autre onglet (constat de Clement, 2026-11-24).
    pub(super) incrustes: std::collections::HashSet<TabId>,
    /// La Notice et les astuces (`app/aide.rs`).
    aide: aide::EtatAide,
    /// Ce que la verification d'apres mise a jour a repare, dit une fois l'interface prete.
    message_demarrage: Option<String>,
    /// Notes des versions (copie du profil, relue sur GitHub) : `app/nouveautes.rs`.
    nouveautes: crate::nouveautes::Copie,
    /// Lecture sur GitHub en cours (une seule a la fois).
    nouveautes_en_cours: bool,
    /// Premier demarrage d'une nouvelle version : la carte « Trame est a jour » reste a poser.
    annonce_version: Option<String>,
    /// Page a charger dans un onglet des qu'il est entierement mis en place.
    navigation_differee: std::collections::HashMap<TabId, String>,
    /// Les extensions du dossier ont-elles ete comparees a celles du moteur (au demarrage) ?
    extensions_alignees: bool,
    /// Les onglets de la session ont-ils ete ouverts ? (apres la reponse du moteur, 3 s au plus)
    restaure: bool,
    /// Ajouts de demarrage, sans message ni rechargement.
    ajouts_silencieux: std::collections::HashSet<String>,
    /// Onglets dont la premiere navigation n'a pas encore abouti, et ceux a recharger des la
    /// fin de leur chargement (voir `recharger_page_active`).
    premier_chargement: std::collections::HashMap<TabId, u64>,
    /// Onglets deja recharges une fois par le filet de securite (jamais deux).
    secours_faits: std::collections::HashSet<TabId>,
    recharger_apres_chargement: std::collections::HashSet<TabId>,
    /// Images manquantes (`app/images.rs`) : releves prevus, relances par site, pages de formulaire.
    releves_images: std::collections::HashMap<TabId, images::ReleveAttendu>,
    relances_images: std::collections::HashMap<String, images::Relance>,
    documents_envoyes: std::collections::HashMap<TabId, String>,
    /// Nettoyage des adresses : (actif, garder l'affiliation), partage avec les gardes de
    /// navigation (qui vivent dans les webviews, hors de la boucle).
    nettoyage: std::sync::Arc<(std::sync::atomic::AtomicBool, std::sync::atomic::AtomicBool)>,
    /// Portier « tunnel obligatoire » : `true` quand le reglage est allume ET qu'aucun tunnel n'est
    /// monte. Partage avec les gardes de navigation, qui refusent alors tout site.
    tunnel_bloque: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Le site de chaque onglet EPINGLE, partage avec les gardes de navigation. Choix de Clement
    /// (2026-12-13) : un epingle garde SON site — un lien vers un autre site s'ouvre dans un onglet
    /// normal, la tuile ne se fait pas remplacer en douce.
    sites_epingles: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<TabId, String>>>,
    /// Les navigations DEMANDEES pour un onglet (barre d'adresse, Couture) : elles se font dans
    /// l'onglet, meme epingle, parce qu'on l'a demande. Consommees par le garde de navigation.
    navigations_voulues: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<TabId>>>,
    /// Les domaines dont l'utilisateur a autorise les fenetres, partages avec les gardes de
    /// creation de fenetre (meme raison que `sites_epingles` : la decision se prend dans la
    /// webview, sans acces a `self`).
    fenetres_autorisees: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// Dernier geste adresse a une extension (clic sur son icone, installation) et sa duree de
    /// validite. Une fenetre demandee pendant ce delai vient de l'extension, pas d'une pub : Joko
    /// non connectee ouvre sa page de connexion par `chrome.tabs.create`, que WebView2 presente
    /// comme une fenetre surgissante de la page (bloquee, « rien ne s'ouvre », 2026-12-14).
    geste_extension: std::sync::Arc<std::sync::Mutex<Option<(std::time::Instant, std::time::Duration)>>>,
    /// Le tunnel monte, s'il y en a un (sa description), et l'instant de la derniere verification.
    tunnel: Option<String>,
    tunnel_verifie: u64,
    /// Serveur MCP : l'interrupteur a chaud (le port s'ouvre au demarrage ou a la premiere
    /// activation, et se ferme sans se detacher), le port reellement tenu, et les lectures de
    /// texte en attente de la reponse du moteur.
    mcp_drapeau: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// « L'IA peut agir », vu du fil d'écoute (annonce et refus des actions).
    mcp_actions_drapeau: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    mcp_port: u16,
    mcp_attente: Vec<mcp::AttenteTexte>,
    /// Instants des dernières ouvertures par l'IA (au plus 20 par minute).
    mcp_ouvertures: Vec<u64>,
    /// La configuration WireGuard importee (VPN integre) : sans la cle privee, qui vit chiffree
    /// dans `tunnel.cle` et ne sert qu'au tunnel lui-meme.
    tunnel_actif: Option<crate::tunnel::Configuration>,
    /// Pourquoi le tunnel integre n'a pas pu se monter, la derniere fois. Une phrase lisible, que
    /// l'interface affiche : sans elle, un tunnel muet ne laissait aucune trace visible (constat
    /// de Clement, 2026-11-28 : « ca fonctionne pas », et rien a lire). Effacee des que ca monte.
    tunnel_erreur: Option<String>,
    /// Instant du dernier import de configuration réussi. L'interface s'en sert pour proposer le
    /// redémarrage : réimporter **le même** profil (pour ajouter des identifiants) ne change pas son
    /// identité, donc sans ce compteur la proposition ne viendrait jamais.
    tunnel_importe_le: u64,
    /// Le mandataire SOCKS5 qui fait passer les pages dans le tunnel, quand il tourne. Il doit
    /// demarrer AVANT la premiere webview : le proxy de WebView2 est fixe a la creation de
    /// l'environnement, et ne se change plus ensuite.
    mandataire: Option<crate::mandataire::Mandataire>,
    /// Adresses refusees au reseau (`bloquer` des extensions allumees), partagees avec le
    /// gestionnaire `WebResourceRequested` de chaque onglet.
    blocage: crate::moteur_ext::Blocage,
    /// Coup d'oeil : l'apercu flottant, son adresse courante, son ombre.
    apercu: Option<WebView>,
    /// Trame est-il le navigateur par defaut ? `None` tant que ce n'est pas verifie.
    par_defaut: Option<bool>,
    /// Le panneau droit montre (ou a montre) la fenetre d'une extension, pas les regles.
    zap_montre_extension: bool,
    /// Le panneau de droite montre le volet « Favoris » (`ui/favoris.html`, 2026-12-12).
    volet_favoris: bool,
    /// Icônes demandées pour la teinte dynamique alors que leur onglet était AFFICHÉ : seule leur
    /// réponse donne une couleur (`capturer_icone_si_utile`, `UserEvent::IconeImage`).
    icone_pour_couleur: std::cell::RefCell<std::collections::HashSet<TabId>>,
    /// Relectures de l'icône de l'onglet affiché : (onglet, adresse de l'icône, lectures faites,
    /// dernière lecture, image de la lecture précédente). Voir `relire_icone_affichee`.
    relecture_icone: Option<(TabId, String, u8, u64, Option<String>)>,
    /// Icônes à garder pour un accès rapide ou un favori, en cours de lecture : onglet → (image
    /// de la lecture précédente, lectures faites, dernière lecture). Gardée seulement quand deux
    /// lectures de suite rendent la même image : la première est générique (voir
    /// `relire_icone_affichee`). Voir `capturer_icone_si_utile`, `relire_icones_carnet`.
    icone_carnet: std::cell::RefCell<std::collections::HashMap<TabId, (String, u8, u64)>>,
    /// Caches du moteur au démarrage (`nettoyage.rs`) : taille avant, et ce qui a été libéré.
    bilan_nettoyage: crate::nettoyage::Bilan,
    /// Chaque image d'icône reçue → l'adresse de l'icône pour laquelle on l'a vue d'abord. Une
    /// même image rendue pour deux icônes différentes est l'image GÉNÉRIQUE de WebView2 (la même
    /// pour tous les sites) : jamais gardée (`UserEvent::IconeImage`).
    images_icones: std::cell::RefCell<std::collections::HashMap<String, String>>,
    apercu_url: String,
    /// Heure du dernier lien ouvert a cote (`ouvrir_lien_a_cote`) : pas de rafale d'onglets.
    dernier_lien_a_cote: u64,
    ombre_apercu: Option<crate::ombre::Ombre>,
    /// Onglets mis en pause par le moteur, et ceux pour lesquels la demande est faite.
    en_pause: std::collections::HashSet<TabId>,
    pause_demandee: std::collections::HashSet<TabId>,
    /// Adresses nettoyees depuis le demarrage (affiche dans les reglages).
    adresses_nettoyees: u64,
    /// Requetes refusees par le blocage des extensions, et ce qui en a deja ete journalise.
    adresses_bloquees: u64,
    blocages_journalises: std::collections::HashSet<(TabId, String)>,
    /// Derniere mesure complete de la sonde (memoire, extensions, memoire libre).
    derniere_mesure: probe::Mesure,
    /// Nombre d'onglets ouverts permis par la memoire libre (voir `model::budget_adapte`),
    /// recalcule a chaque mesure seulement.
    budget_memoire: Option<usize>,
    /// Mesure en cours du cout d'une extension : (identifiant, memoire des extensions avant,
    /// instant, allumage ?). Le cout se lit 12 s apres l'operation, par difference.
    mesure_extension: Option<(String, f64, u64, bool)>,
    /// Profil WebView2 du panneau droit (`None` : principal). Une popup d'extension d'un fil
    /// cloisonne doit s'ouvrir dans le profil de la cloison, sinon l'extension n'y existe pas.
    zap_profil: Option<String>,
    /// Sonde `TRAME_REVEILLER` (diagnostic, mesures) : reveiller tous les onglets au demarrage.
    reveil_demande: bool,
    /// Installations en cours (libelles), affichees par l'interface.
    installations: Vec<String>,
    /// Noms lisibles des extensions qui viennent d'etre installees, le temps que le moteur reponde.
    noms_en_attente: std::collections::HashMap<String, String>,
    /// Liste des extensions Chrome du disque (voir `liste_extensions_chrome`).
    cache_extensions_chrome: std::cell::RefCell<Option<Vec<Value>>>,
    fermes: Vec<Onglet>,
    defilement_a_restaurer: std::collections::HashMap<TabId, f64>,

    memoire_mo: f64,
    memoire_processus: usize,
    demarrage_ms: u64,
    surfaces_verifiees: bool,
    /// Les épinglés sont réveillés une fois, quelques secondes après le démarrage (après l'onglet
    /// affiché) : une messagerie épinglée doit recevoir sans qu'on l'ait ouverte.
    epingles_reveilles: bool,
    derniere_taille: (u32, u32),
    /// La fenetre etait agrandie au dernier redimensionnement (bouton agrandir / restaurer).
    agrandie: bool,
    dernier_tick: u64,
    derniere_sauvegarde: u64,
    modifie: bool,
    dernier_toast: u64,
    /// Derniere fenetre surgissante bloquee (onglet d'origine, adresse) : le bouton « Ouvrir à
    /// côté » du toast l'ouvre si l'utilisateur la voulait (voir `NouvelleFenetre`).
    surgissante_bloquee: Option<(TabId, String)>,

    // ---- carnet et outils (voir `app/outils.rs`)
    favoris: Vec<crate::carnet::Favori>,
    /// Dossiers de favoris crees (`favoris-dossiers.json`), dans l'ordre choisi.
    favoris_dossiers: Vec<String>,
    /// Acces rapides (sites), distincts des favoris (pages) depuis le 2026-11-22.
    acces: Vec<crate::carnet::Acces>,
    /// Groupes d'acces rapides, dans l'ordre d'affichage (un groupe peut etre vide).
    acces_groupes: Vec<String>,
    guets: Vec<crate::carnet::Guet>,
    sentinelle: Option<outils::Sentinelle>,
    /// Le prochain element designe dans la page est pour un guet (et non une regle de masquage).
    selection_guet: bool,
    /// Adresse deja gardee dans la memoire de lecture, par onglet.
    lectures_faites: std::collections::HashMap<TabId, String>,
    /// Page affichee et depuis quand (la lecture n'est gardee qu'apres quelques secondes).
    lecture_vue: Option<(TabId, String, u64)>,
    /// Generation de la recherche dans la memoire de lecture (une frappe plus recente l'arrete).
    recherche_lecture: std::sync::Arc<std::sync::atomic::AtomicU64>,
    dernier_guet: u64,
    /// La separation du cote a cote est en train d'etre deplacee.
    cote_glisse: bool,
    /// Le curseur est sur la separation (curseur de redimensionnement affiche).
    cote_survol: bool,
    /// Dernier defilement impose a une page liee (pour ne pas renvoyer l'echo).
    echo_defilement: Option<(TabId, f64)>,
    /// Sonde `TRAME_IPC` (diagnostic) : messages de la barre a rejouer, un par battement.
    sonde_ipc: std::collections::VecDeque<String>,
    /// Onglet sorti dans sa mini-fenetre (video flottante avec ses commandes), voir `flottant.rs`.
    flottant: Option<flottant::Flottant>,
    /// Demande de mini-fenetre en attente : seule la boucle d'evenements peut creer la fenetre.
    flottant_demande: Option<TabId>,
    /// Derniere place de la mini-fenetre (position, taille), reprise a la sortie suivante.
    flottant_place: Option<(tao::dpi::PhysicalPosition<i32>, tao::dpi::PhysicalSize<u32>)>,

    // ---- sauvegarde et restauration (voir `sauvegarde.rs`)
    /// Archive lue et verifiee, qui attend une confirmation : (fichier, resume, contenus).
    restauration: Option<(std::path::PathBuf, String, Vec<String>)>,
    /// Compte rendu de la derniere restauration, a annoncer au premier battement (la barre
    /// n'existe pas encore quand les donnees sont lues).
    message_restauration: Option<String>,
    /// Trame doit se fermer : une restauration s'applique au demarrage suivant.
    quitter: bool,
    /// Le moteur WebView2 s'est arrete, a cet instant : une relance suit (voir `moteur_perdu`).
    moteur_perdu: Option<u64>,
    /// Trame a renonce a relancer : il attend que la boite de Windows soit fermee.
    moteur_abandonne: bool,

    // ---- sauvegarde automatique (voir `sauvegarde_auto.rs`)
    /// Derniere sauvegarde automatique (instant, fichier, erreur), relu au demarrage.
    auto_etat: crate::sauvegarde_auto::Etat,
    /// Chemin de l'archive que l'automatisation est en train d'ecrire. `None` = sauvegarde
    /// manuelle : c'est ce qui distingue les deux dans `fin_sauvegarde`.
    auto_en_cours: Option<std::path::PathBuf>,
    /// Une tentative a echoue : on n'insiste pas a chaque battement (une heure d'attente).
    auto_prochain_essai: u64,
    /// Instant d'une nouvelle tentative de purge des profils prives (0 = rien a reprendre).
    purge_prives_prochain: u64,
}

/// « Ranger par site » à défaire : (moment, fils d'avant, fil de chaque onglet d'avant).
type DefaireSite = (u64, Vec<Fil>, Vec<(TabId, ThreadId)>);

mod aide;
mod ajuster;
mod depannage;
mod nouveautes;
mod rangement;
mod rangement_existant;
mod fenetre;
mod flottant;
mod outils;
mod demarrage;
mod geometrie;
mod onglets;
mod battement;
mod moteur;
mod etat;
mod historique;
mod images;
mod evenements;
mod messages;
mod commandes;
mod zappeur;
mod sauvegarde_profil;
mod cloisons;
mod mcp;


/// Mesure la taille naturelle d'une fenetre d'extension : la boite du `body` (ses marges
/// comprises), pas celle de la fenetre — sinon elle ne pourrait jamais retrecir.
const MESURE_POPUP: &str = r#"(function(){
  var b = document.body; if (!b) return JSON.stringify([0,0]);
  var r = b.getBoundingClientRect(), s = getComputedStyle(b);
  var l = Math.ceil(r.width + parseFloat(s.marginLeft||0) + parseFloat(s.marginRight||0));
  var h = Math.ceil(Math.max(r.height + parseFloat(s.marginTop||0) + parseFloat(s.marginBottom||0), b.scrollHeight));
  return JSON.stringify([l, h]);
})()"#;

/// Position et taille d'une zone, en pixels physiques entiers.
fn rect_physique(r: wry::Rect) -> (i32, i32, i32, i32) {
    let (x, y) = match r.position {
        tao::dpi::Position::Physical(p) => (p.x, p.y),
        tao::dpi::Position::Logical(p) => (p.x.round() as i32, p.y.round() as i32),
    };
    let (l, h) = match r.size {
        tao::dpi::Size::Physical(s) => (s.width as i32, s.height as i32),
        tao::dpi::Size::Logical(s) => (s.width.round() as i32, s.height.round() as i32),
    };
    (x, y, l, h)
}

/// Les arguments du moteur quand le tunnel intégré tourne.
///
/// Le proxy seul ne suffit pas : WebRTC sort en UDP **à côté** du proxy, et une page lisait la
/// vraie adresse du poste par un serveur STUN alors que tout le reste passait par le VPN (mesure
/// du 2026-11-26, `outils/eprouver-fuites.mjs`). `disable_non_proxied_udp` interdit à WebRTC tout
/// UDP hors proxy : les visios passent alors par le tunnel, en TCP. On reprend aussi les arguments
/// par défaut de wry, que `with_additional_browser_args` remplace.
///
/// Piège mesuré : WebView2 **ignore** `--force-webrtc-ip-handling-policy` (le nom de Chrome, la
/// fuite restait) et n'obéit qu'à `--webrtc-ip-handling-policy`.
pub fn arguments_navigateur_tunnel(port: u16) -> String {
    format!(
        "{} --proxy-server=socks5://127.0.0.1:{port} \
         --webrtc-ip-handling-policy=disable_non_proxied_udp",
        ARGUMENTS_NAVIGATEUR
    )
}

/// Les arguments du moteur, toujours (avec ou sans tunnel) : ceux de wry par défaut, plus
/// `--disable-direct-composition-video-overlays`.
///
/// Constat de Clément (2026-12-07, RTX 4060, deux écrans) : en plein écran, sur une vidéo
/// d'anime-sama, une IMAGE FIGÉE du curseur restait quelques secondes sur la vidéo alors que le
/// vrai pointeur partait ailleurs (jusqu'à l'autre écran). La vidéo plein écran passe par une
/// couche matérielle de la carte graphique (« overlay » DirectComposition / MPO), qui garde
/// l'image du curseur sur certaines cartes NVIDIA à plusieurs écrans — défaut connu de Chromium et
/// d'Edge. Couper ces couches pour la vidéo (le moteur la compose comme le reste de la page) a fait
/// disparaître l'image figée : essai de Clément sur son Trame le 2026-12-07. Coût : un peu plus de
/// travail pour la carte graphique, sans effet visible.
///
/// Ces arguments valent pour tout l'environnement WebView2 : chaque webview doit passer les mêmes
/// (`habiller`), sinon la création échoue.
pub const ARGUMENTS_NAVIGATEUR: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-direct-composition-video-overlays";

/// Réglages → Général → « Accélération matérielle » coupée : le moteur dessine sans la carte
/// graphique (`--disable-gpu`, comme l'interrupteur de Chrome, Edge ou Opera). Demande de
/// Clément (2026-12-08). Plus lent sur les pages lourdes et la vidéo 4K ; ne vaut qu'au démarrage.
pub fn avec_acceleration(arguments: String, acceleration: bool) -> String {
    if acceleration {
        arguments
    } else {
        format!("{arguments} --disable-gpu")
    }
}

/// Delai avant la mise en pause d'un onglet cache (5 min ; `TRAME_PAUSE_APRES_S` pour les tests).
fn pause_apres_ms() -> u64 {
    std::env::var("TRAME_PAUSE_APRES_S")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|s| s * 1000)
        .unwrap_or(300_000)
}

/// Delai avant le rechargement de secours d'un onglet dont le premier chargement n'aboutit pas.
const SECOURS_CHARGEMENT_MS: u64 = 12_000;
/// Meme chose quand le chargement a commence : une page lente n'est pas une page bloquee.
const SECOURS_CHARGEMENT_LENT_MS: u64 = 30_000;

/// Un onglet cache passe en memoire basse apres ce delai : assez long pour qu'un aller-retour
/// rapide entre deux onglets ne fasse pas osciller le moteur, assez court pour que le gain
/// arrive avant la veille (qui, elle, detruit la webview).
const MEMOIRE_BASSE_APRES_MS: u64 = 20_000;

/// Bornes du zoom : en dessous de 50 % un site devient illisible, au-dessus de 200 % la
/// navigation n'a plus de sens sur un ecran de portable.
const ZOOM_MIN: f64 = 0.5;
const ZOOM_MAX: f64 = 2.0;

/// Le canevas d'une webview **de contenu** : blanc, comme celui de Chrome.
///
/// Mesure du 2026-11-26 (Clément, « on voit rien » sur AliExpress) : ce site laisse `html` et
/// `body` transparents — `background-color: rgba(0, 0, 0, 0)` sur les deux, releve dans Chrome
/// au meme instant. Un site qui ne peint aucun fond laisse donc voir le canevas de la webview.
/// Regle sur la couleur de la teinte, ce canevas affichait `#060d14` sous un texte prevu pour du
/// blanc : gris sur bleu nuit, illisible. Chrome peint blanc ; on fait pareil.
///
/// Le canevas de la teinte garde son role la ou il est juste : les surfaces internes (rail,
/// barre, pages `trame://`, zappeur), qui peignent leur propre fond de toute facon.
const TOILE: (u8, u8, u8, u8) = (255, 255, 255, 255);

/// Ramene un facteur de zoom dans les bornes, arrondi au dixieme.
pub fn zoom_borne(facteur: f64) -> f64 {
    if !facteur.is_finite() {
        return 1.0;
    }
    ((facteur.clamp(ZOOM_MIN, ZOOM_MAX)) * 10.0).round() / 10.0
}

/// Facteur suivant, par pas de 10 %, en restant dans les bornes.
pub fn zoom_suivant(actuel: f64, sens: i32) -> f64 {
    let pas = if sens >= 0 { 0.1 } else { -0.1 };
    zoom_borne(actuel + pas)
}

/// Analyse la sonde `TRAME_EXT_ETAT` : `<id>` (allumer) ou `<id>=on` / `<id>=off`.
///
/// Une sonde, pas une fonctionnalite : elle permet a `outils/verifier-app.mjs` d'allumer une
/// extension sans souris, puis de verifier que ce choix a bien ete ecrit et relu.
pub fn analyser_sonde_etat(valeur: &str) -> Option<(String, bool)> {
    let (id, actif) = match valeur.rsplit_once('=') {
        Some((id, sens)) => {
            let actif = !matches!(
                sens.trim().to_ascii_lowercase().as_str(),
                "off" | "0" | "non" | "false"
            );
            (id, actif)
        }
        None => (valeur, true),
    };
    let id = id.trim();
    (!id.is_empty()).then(|| (id.to_string(), actif))
}

/// Ce qu'il y a a faire d'un telechargement qui vient de se terminer.
#[derive(Debug, PartialEq, Eq)]
pub enum SuiteTelechargement {
    /// Le magasin a fait telecharger un paquet : on l'installe a sa place.
    InstallerPaquet,
    /// Le magasin a refuse de servir : on reprend par cet identifiant, avec notre point d'entree.
    InstallerIdentifiant(String),
    /// Telechargement ordinaire : il reste dans « telechargements ».
    Ordinaire,
}

/// Decide du sort d'un telechargement, sans toucher a rien.
///
/// Deux reconnaissances, et deux seulement :
/// - **le magasin** (`crx::du_magasin`) : la fiche a demande une installation, ou elle a redirige
///   vers `permanently-removed.invalid` en gardant l'identifiant ;
/// - **le paquet** (`crx::fichier_est_paquet`) : le fichier recu est un CRX.
///
/// Un `.crx` telecharge depuis un autre site reste un simple fichier : Trame n'installe pas en
/// silence un paquet venu d'ailleurs.
pub fn suite_telechargement(
    url: &str,
    chemin: Option<&Path>,
    reussi: bool,
) -> SuiteTelechargement {
    if !crate::crx::du_magasin(url) {
        return SuiteTelechargement::Ordinaire;
    }
    if reussi {
        if let Some(fichier) = chemin {
            if crate::crx::fichier_est_paquet(fichier) {
                return SuiteTelechargement::InstallerPaquet;
            }
        }
    }
    match crate::crx::identifiant(url) {
        Some(id) => SuiteTelechargement::InstallerIdentifiant(id),
        None => SuiteTelechargement::Ordinaire,
    }
}

/// Chemin libre pour un telechargement : `rapport.pdf`, puis `rapport (2).pdf`, etc.
///
/// Ecraser un fichier deja telecharge serait une perte de donnees silencieuse ; le suffixe
/// numerote est ce que fait un navigateur, et il rend le dossier lisible. Les telechargements
/// passent desormais par `telechargements::destination`, qui tient compte de ceux en cours ;
/// celle-ci reste pour son test.
#[cfg_attr(not(test), allow(dead_code))]
pub fn nom_libre(dossier: &Path, nom: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(dossier);
    let base = Path::new(nom);
    let tronc = base
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "telechargement".to_string());
    let extension = base
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    let mut candidat = dossier.join(format!("{tronc}{extension}"));
    let mut numero = 2;
    while candidat.exists() && numero < 1000 {
        candidat = dossier.join(format!("{tronc} ({numero}){extension}"));
        numero += 1;
    }
    candidat
}

/// Barre de recherche dans la page (Ctrl+F), embarquee a la compilation.
const RECHERCHE_PAGE: &str = include_str!("../ui/recherche.js");

/// Contexte WebView2 partage par toutes les webviews.
///
/// Deux raisons, et les deux comptent :
/// 1. **un seul dossier de donnees**, fixe une fois pour toutes (dans le profil) : c'est lui qui
///    porte les cookies, les connexions aux extensions et les service workers ;
/// 2. WebView2 exige que toutes les webviews d'un meme dossier partagent le meme environnement —
///    un contexte unique est donc la bonne facon de le garantir.
static CONTEXTE_WEBVIEW: std::sync::OnceLock<std::sync::Mutex<wry::WebContext>> =
    std::sync::OnceLock::new();

/// Prepare (une fois) le contexte WebView2 sur un dossier de donnees donne.
fn preparer_contexte(dossier: &Path) {
    let _ = CONTEXTE_WEBVIEW.set(std::sync::Mutex::new(wry::WebContext::new(Some(
        dossier.to_path_buf(),
    ))));
}

/// Emprunte le contexte partage le temps de construire une webview.
///
/// Le verrou n'est tenu que pendant la construction : la boucle d'evenements est sur un seul
/// fil, il n'y a donc aucune contention, et aucune reference ne survit au-dela du `build`.
fn verrou_contexte() -> std::sync::MutexGuard<'static, wry::WebContext> {
    CONTEXTE_WEBVIEW
        .get()
        .expect("contexte WebView2 prepare au demarrage")
        .lock()
        .expect("verrou du contexte WebView2")
}

/// Efface les profils WebView2 jetables d'une navigation privee precedente.
///
/// Un profil prive vit dans `<dossier WebView2>/EBWebView/WV2Profile_prive-<id>`. Sa session
/// n'est jamais ecrite : rien ne le rouvrira. Le laisser sur le disque garderait les cookies,
/// les connexions et le cache d'une session censee ne rien laisser derriere elle.
///
/// **Effacer le dossier ne suffit pas** (mesure du 2026-11-23) : Chromium garde la liste des
/// profils connus dans `EBWebView\Local State` et **recree le dossier au demarrage suivant**,
/// avec `History`, `Cookies`, `Login Data` et le reste. Il faut donc d'abord le faire oublier,
/// puis effacer. Appele au demarrage et une seconde fois quelques secondes plus tard, parce que
/// le moteur peut reecrire `Local State` pendant qu'il s'installe.
fn purger_profils_prives(dossier_webview2: &std::path::Path) -> usize {
    let racine = dossier_webview2.join("EBWebView");
    let Ok(entrees) = std::fs::read_dir(&racine) else {
        return 0;
    };
    let noms: Vec<String> = entrees
        .flatten()
        .filter_map(|entree| {
            let chemin = entree.path();
            let nom = chemin.file_name()?.to_str()?.to_string();
            if chemin.is_dir() && nom.starts_with("WV2Profile_prive-") {
                Some(nom)
            } else {
                None
            }
        })
        .collect();
    if noms.is_empty() {
        return 0;
    }
    faire_oublier_profils(&racine.join("Local State"), &noms);
    for nom in &noms {
        let chemin = racine.join(nom);
        match std::fs::remove_dir_all(&chemin) {
            Ok(()) => info!("profil prive efface : {}", chemin.display()),
            // Un dossier encore tenu par le moteur n'est pas une panne : la seconde passe le
            // reprendra.
            Err(e) => info!("profil prive non efface ({}) : {e}", chemin.display()),
        }
    }
    // Le nombre de profils VUS : c'est lui qui decide si une seconde passe est utile, et un
    // dossier qu'on n'a pas pu effacer doit la declencher aussi.
    noms.len()
}

/// Retire les profils prives de `Local State`, la liste des profils connus de Chromium.
///
/// Ne touche qu'aux deux tables qui nomment un profil (`profile.info_cache` et
/// `variations_google_groups`), et seulement pour les noms commencant par `WV2Profile_prive-`.
/// Un fichier illisible est laisse tel quel : on ne detruit jamais un `Local State` qu'on n'a
/// pas su lire.
fn faire_oublier_profils(local_state: &std::path::Path, profils: &[String]) -> usize {
    let Ok(texte) = std::fs::read_to_string(local_state) else {
        return 0;
    };
    let Ok(mut valeur) = serde_json::from_str::<serde_json::Value>(texte.trim_start_matches('\u{feff}')) else {
        alerte!("Local State illisible : les profils prives resteront listes");
        return 0;
    };
    let mut retires = 0;
    for table in ["profile", "variations_google_groups"] {
        let Some(objet) = valeur
            .get_mut(table)
            .and_then(|t| if table == "profile" { t.get_mut("info_cache") } else { Some(t) })
            .and_then(|t| t.as_object_mut())
        else {
            continue;
        };
        for nom in profils {
            if objet.remove(nom).is_some() {
                retires += 1;
            }
        }
    }
    if retires == 0 {
        return 0;
    }
    match serde_json::to_string(&valeur) {
        Ok(sortie) => {
            if let Err(e) = crate::profile::ecrire_atomique(local_state, &sortie) {
                alerte!("Local State non reecrit ({e}) : les profils prives resteront listes");
                return 0;
            }
            info!("Local State : {retires} entree(s) de profil prive retirees");
        }
        Err(e) => alerte!("Local State non serialise ({e})"),
    }
    retires
}

impl App {
    pub fn nouveau(window: Window, profil: Profil, proxy: EventLoopProxy<UserEvent>) -> App {
        // Tout ce dont le navigateur a besoin vit dans le profil :
        //  1. l'interface y est installee (miroir de la version livree) ;
        //  2. le profil WebView2 (cookies, connexions, extensions) y est rapatrie s'il vivait
        //     encore a cote de l'executable ;
        //  3. le contexte WebView2 est cree sur ce dossier, une fois pour toutes.
        ressources::au_demarrage(profil.racine());
        let webview2 = profil.rapatrier_webview2();
        // Le moteur d'une instance qui vient de fermer tient encore le dossier : on l'attend,
        // sinon la barre et le rail ne se creent pas (0x8007139F, voir `attendre_moteur_libre`).
        let attendu = crate::profile::attendre_moteur_libre(&webview2);
        if attendu > 0 {
            info!("moteur precedent encore present : {attendu} ms d'attente avant de demarrer");
        }
        // AVANT `preparer_contexte` : des que le moteur demarre, il lit la liste des profils de
        // `Local State`, rouvre celui d'une navigation privee precedente et en tient les
        // fichiers — la purge echouerait alors sur « fichier utilise par un autre processus »
        // (mesure du 2026-11-23 09:23). Rend le nombre de profils prives VUS : s'il y en avait,
        // une seconde passe est armee, au cas ou le moteur en recreerait un.
        let prives_vus = purger_profils_prives(&webview2);
        preparer_contexte(&webview2);
        info!("profil WebView2 : {}", webview2.display());
        // Etat de la sauvegarde automatique, relu avant que le champ `profil` ne bouge.
        let racine_auto = profil.racine().to_path_buf();
        // La configuration du tunnel integre, relue elle aussi avant le deplacement du profil.
        // L'ancien rangement (une seule configuration, deux fichiers a la racine) est repris au
        // passage : une mise a jour ne doit pas faire perdre la configuration deja importee.
        if let Some(id) = crate::tunnel::migrer(profil.racine()) {
            info!("tunnel : ancienne configuration reprise dans tunnels/{id}");
        }
        let tunnel_actif = crate::tunnel::charger_active(profil.racine());

        let mut app = App {
            window,
            plein_ecran: None,
            plein_ecran_quitte: None,
            plein_ecran_a_revoir: None,
            fenetre_basculee: false,
            profil,
            proxy,
            session: Session::default(),
            actif: None,
            rail_replie: false,
            vue_trame: false,
            panneau_ouvert: false,
            panneau_numero: 0,
            panneau_hauteur: HAUTEUR_PANNEAU,
            panneau_zone: None,
            popup_taille: None,
            ombre_menu: None,
            menu_sonde_fait: false,
            apercu_sonde_fait: false,
            sonde_js_faite: false,
            ombre_popup: None,
            rail: None,
            barre: None,
            vue: None,
            zap: None,
            webviews: std::collections::HashMap::new(),
            flottant: None,
            flottant_demande: None,
            flottant_place: None,
            zap_regles: Vec::new(),
            zap_comptes: std::collections::HashMap::new(),
            zap_ajouts: Vec::new(),
            zap_captures: std::collections::HashMap::new(),
            zap_capture_suivante: 1,
            sonores: std::collections::HashSet::new(),
            muets: std::collections::HashSet::new(),
            telechargements: Vec::new(),
            dossier_dl: std::rc::Rc::new(std::cell::RefCell::new(PathBuf::new())),
    onglets_du_telechargement: std::collections::HashMap::new(),
            etat_a_envoyer: false,
            dernier_envoi_etat: std::time::Instant::now(),
            maj_a_installer: false,
            maj: None,
            zap_ouvert: false,
            choix_zap: None,
            choix_zap_fini: false,
            panneau_extension: None,
            panneau_demande: std::env::var("TRAME_PANNEAU").ok().filter(|s| !s.is_empty()),
            nav_demandee: std::env::var("TRAME_NAV").ok().filter(|s| !s.is_empty()),
            zoom_demande: std::env::var("TRAME_ZOOM")
                .ok()
                .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok()),
            crx_demande: std::env::var("TRAME_CRX").ok().filter(|s| !s.is_empty()),
            ext_demande: std::env::var("TRAME_EXT").ok().filter(|s| !s.is_empty()),
            ext_etat_demande: std::env::var("TRAME_EXT_ETAT")
                .ok()
                .filter(|s| !s.is_empty())
                .and_then(|s| analyser_sonde_etat(&s)),
            zooms: std::collections::HashMap::new(),
            zoom_manuel: std::collections::HashMap::new(),
            ajustements: std::collections::HashMap::new(),
            chrome_disponibles: Vec::new(),
            extensions: Vec::new(),
            historique: Vec::new(),
            derniere_visite: Default::default(),
            ext_storage: Value::Object(serde_json::Map::new()),
            reglages: Reglages::default(),
            acceleration_moteur: None,
            compte_rendu_reparation: None,
            defaire_site: None,
            restauration_choix: None,
            extensions_chrome: PathBuf::new(),
            extensions_chrome_amorcees: false,
            moteur_extensions: None,
            moteur_interroge: false,
            sonde_chrome: std::env::var("TRAME_EXT_CHROME")
                .ok()
                .filter(|s| !s.is_empty())
                .map(|id| (id, 0)),
            installations: Vec::new(),
            cache_depuis: std::collections::HashMap::new(),
            en_memoire_basse: std::collections::HashSet::new(),
            incrustes: std::collections::HashSet::new(),
            aide: aide::EtatAide::default(),
            message_demarrage: None,
            nouveautes: crate::nouveautes::Copie::default(),
            nouveautes_en_cours: false,
            annonce_version: None,
            zap_profil: None,
            derniere_mesure: probe::Mesure::default(),
            nettoyage: std::sync::Arc::new((
                std::sync::atomic::AtomicBool::new(true),
                std::sync::atomic::AtomicBool::new(true),
            )),
            tunnel_bloque: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sites_epingles: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            navigations_voulues: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            fenetres_autorisees: std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            geste_extension: std::sync::Arc::new(std::sync::Mutex::new(None)),
            tunnel: None,
            tunnel_verifie: 0,
            mcp_drapeau: None,
            mcp_actions_drapeau: None,
            mcp_port: crate::mcp::PORT_DEFAUT,
            mcp_attente: Vec::new(),
            mcp_ouvertures: Vec::new(),
            tunnel_actif,
            tunnel_erreur: None,
            tunnel_importe_le: 0,
            mandataire: None,
            blocage: crate::moteur_ext::Blocage::default(),
            adresses_nettoyees: 0,
            adresses_bloquees: 0,
            blocages_journalises: std::collections::HashSet::new(),
            en_pause: std::collections::HashSet::new(),
            apercu: None,
            par_defaut: None,
            zap_montre_extension: false,
            volet_favoris: false,
            icone_pour_couleur: std::cell::RefCell::new(std::collections::HashSet::new()),
            relecture_icone: None,
            icone_carnet: std::cell::RefCell::new(std::collections::HashMap::new()),
            bilan_nettoyage: crate::nettoyage::Bilan { avant: 0, libere: 0 },
            images_icones: std::cell::RefCell::new(std::collections::HashMap::new()),
            apercu_url: String::new(),
            dernier_lien_a_cote: 0,
            ombre_apercu: None,
            pause_demandee: std::collections::HashSet::new(),
            budget_memoire: None,
            mesure_extension: None,
            premier_chargement: std::collections::HashMap::new(),
            navigation_differee: std::collections::HashMap::new(),
            extensions_alignees: false,
            restaure: false,
            ajouts_silencieux: std::collections::HashSet::new(),
            secours_faits: std::collections::HashSet::new(),
            recharger_apres_chargement: std::collections::HashSet::new(),
            releves_images: std::collections::HashMap::new(),
            relances_images: std::collections::HashMap::new(),
            documents_envoyes: std::collections::HashMap::new(),
            reveil_demande: std::env::var("TRAME_REVEILLER").map(|v| !v.is_empty()).unwrap_or(false),
            noms_en_attente: std::collections::HashMap::new(),
            cache_extensions_chrome: std::cell::RefCell::new(None),
            fermes: Vec::new(),
            defilement_a_restaurer: std::collections::HashMap::new(),
            memoire_mo: 0.0,
            memoire_processus: 0,
            demarrage_ms: maintenant_ms(),
            epingles_reveilles: false,
            surfaces_verifiees: false,
            derniere_taille: (0, 0),
            agrandie: false,
            dernier_tick: maintenant_ms(),
            derniere_sauvegarde: 0,
            modifie: false,
            dernier_toast: 0,
            surgissante_bloquee: None,
            favoris: Vec::new(),
            favoris_dossiers: Vec::new(),
            acces: Vec::new(),
            acces_groupes: Vec::new(),
            guets: Vec::new(),
            sentinelle: None,
            selection_guet: false,
            lectures_faites: std::collections::HashMap::new(),
            lecture_vue: None,
            recherche_lecture: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            dernier_guet: 0,
            cote_glisse: false,
            cote_survol: false,
            echo_defilement: None,
            sonde_ipc: std::env::var("TRAME_IPC")
                .ok()
                .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
                .map(|v| v.into_iter().map(|m| m.to_string()).collect())
                .unwrap_or_default(),
            restauration: None,
            message_restauration: None,
            quitter: false,
            moteur_perdu: None,
            moteur_abandonne: false,
            auto_etat: crate::sauvegarde_auto::lire(racine_auto.as_path()),
            auto_en_cours: None,
            auto_prochain_essai: 0,
            // La purge d'avant le moteur a vu des profils prives : une tentative de plus, une
            // seule, quelques secondes apres le demarrage. Chromium peut avoir recree le dossier
            // dans l'intervalle (mesure du 2026-11-23) ; insister davantage ne converge pas, le
            // moteur recreant a chaque fois ce qu'il connait — le demarrage suivant reprend.
            purge_prives_prochain: if prives_vus > 0 { maintenant_ms() + 5_000 } else { 0 },
        };
        {
            use tao::platform::windows::WindowExtWindows;
            let fenetre = app.window.hwnd();
            app.ombre_menu = crate::ombre::Ombre::nouvelle(fenetre);
            app.ombre_popup = crate::ombre::Ombre::nouvelle(fenetre);
            app.ombre_apercu = crate::ombre::Ombre::nouvelle(fenetre);
            if app.ombre_menu.is_none() {
                alerte!("ombres : fenetre d'ombre impossible, les menus seront sans ombre");
            }
        }
        app.charger_donnees();
        app.jalon("donnees du profil lues");
        // Nettoyage doux, AVANT que le moteur ne se lance (il tiendrait ces fichiers).
        app.bilan_nettoyage = crate::nettoyage::nettoyer_si_besoin(&app.profil.dossier_webview2(), crate::nettoyage::SEUIL_OCTETS);
        if app.bilan_nettoyage.libere > 0 {
            info!(
                "nettoyage doux : {} Mo de caches du moteur liberes (ils en faisaient {} Mo)",
                app.bilan_nettoyage.libere / 1_048_576,
                app.bilan_nettoyage.avant / 1_048_576
            );
            app.jalon("caches du moteur vides");
        }
        app.creer_surfaces();
        app.jalon("surfaces creees (rail, barre)");
        // Les onglets ne sont ouverts qu'une fois le moteur d'extensions interroge (voir
        // `UserEvent::MoteurListe`) : les extensions qui lui manquent sont ajoutees AVANT la
        // premiere page, et celles qu'il a deja ne sont pas reinstallees. Filet : 3 s au plus.
        app.moteur_interroge = true;
        app.interroger_moteur();
        app
    }

    /// Jalon du démarrage dans le journal : « démarrage +N ms : … » depuis la création de
    /// l'application (plan n°2, point 3 : savoir où passent les 1,2 à 1,4 s avant le premier
    /// onglet). Seulement pendant les 30 premières secondes.
    pub(super) fn jalon(&self, etape: &str) {
        let ecoule = maintenant_ms().saturating_sub(self.demarrage_ms);
        if ecoule < 30_000 {
            info!("demarrage +{ecoule} ms : {etape}");
        }
    }

    // ---------------------------------------------------------------- chemins

    /// Dossier de l'interface : celui du profil, installe au demarrage.
    ///
    /// C'est la regle demandee : le navigateur ne depend plus de l'endroit ou se trouve
    /// l'executable. La source livree ne sert qu'au premier demarrage, ou si le profil est en
    /// lecture seule.
    fn racine_ui(&self) -> PathBuf {
        let profil = self.profil.racine().join("ui");
        if profil.join("chrome.html").is_file() {
            return profil;
        }
        match ressources::source() {
            Some(source) => source.join("ui"),
            None => profil,
        }
    }

    /// Les dossiers d'extensions Chrome du profil : actives, desactivees, archives.
    fn dossiers_extensions_chrome(&self) -> extensions_chrome::Dossiers {
        extensions_chrome::Dossiers::depuis(self.extensions_chrome.clone())
    }

    /// Applique les choix persistes a la liste chargee depuis le disque.
    ///
    /// Le manifeste ne donne qu'un defaut (`enabled_by_default`) ; ce qui compte, c'est le
    /// choix de l'utilisateur, **dans les deux sens** : une extension livree eteinte qu'on
    /// allume doit rester allumee au demarrage suivant.
    fn appliquer_etat_extensions(&mut self) {
        for e in self.extensions.iter_mut() {
            e.active = self.reglages.extension_active(&e.id, e.active);
        }
        for (id, actif) in &self.reglages.extensions_etat {
            if self.extensions.iter().any(|e| &e.id == id) {
                info!(
                    "extension {id} : {} (choix memorise)",
                    if *actif { "activee" } else { "coupee" }
                );
            }
        }
        let actives = self.extensions.iter().filter(|e| e.active).count();
        info!(
            "extensions : {actives} active(s) sur {} ({} choix memorise(s))",
            self.extensions.len(),
            self.reglages.extensions_etat.len()
        );
        self.appliquer_blocage();
    }

    /// Reporte les adresses a refuser (extensions allumees) dans l'etat partage avec les
    /// onglets. Effet immediat sur les onglets ouverts, sans les recreer.
    fn appliquer_blocage(&self) {
        let motifs = extensions::motifs_bloques(&self.extensions);
        let n = motifs.len();
        if let Ok(mut m) = self.blocage.motifs.write() {
            *m = motifs;
        }
        info!("blocage reseau : {n} motif(s) actif(s)");
    }

    /// Allume ou coupe une extension Trame, et **memorise le choix** dans `reglages.json`.
    ///
    /// Un seul chemin pour les deux sens (interface, sonde de test) : c'est ce qui garantit
    /// qu'un interrupteur allume ne se rallume pas eteint au demarrage suivant.
    fn basculer_extension(&mut self, id: &str, actif: bool) {
        let Some(nom) = self
            .extensions
            .iter_mut()
            .find(|e| e.id == id)
            .map(|e| {
                e.active = actif;
                e.manifeste.name.clone()
            })
        else {
            self.signaler(&format!("Extension inconnue : {id}."));
            return;
        };
        self.reglages.memoriser_extension(id, actif);
        self.profil.sauver_reglages(&self.reglages);
        info!(
            "extension {id} : {} (choix memorise)",
            if actif { "activee" } else { "coupee" }
        );
        // Le blocage reseau suit tout de suite ; les scripts `js_debut`, eux, sont poses a la
        // creation d'un onglet (ils valent pour les onglets suivants).
        self.appliquer_blocage();
        // L'injection a lieu en fin de chargement : on recharge la page pour que le changement
        // se voie tout de suite, dans les deux sens.
        let suite = if self.recharger_page_active() {
            " — page rechargée"
        } else {
            ""
        };
        self.signaler(&if actif {
            format!("« {nom} » activée{suite}.")
        } else {
            format!("« {nom} » désactivée{suite}.")
        });
        self.pousser_etat();
    }

    /// Extensions Trame livrees : la meme source que l'interface, a cote de l'executable.
    fn racine_extensions_livrees(&self) -> PathBuf {
        ressources::source()
            .map(|source| source.join("extensions"))
            .unwrap_or_else(|| PathBuf::from("extensions"))
    }

    // ---------------------------------------------------------------- acces

    fn trouver(&self, id: TabId) -> Option<&Onglet> {
        self.session.onglets.iter().find(|o| o.id == id)
    }

    /// Le fil de l'onglet affiche : c'est la que va un onglet neuf (il n'a pas de contenu, donc
    /// le tissage ne peut pas le placer). `None` = aucun onglet affiche, le tissage reprend la
    /// main et un fil naitra.
    fn fil_affiche(&self) -> Option<ThreadId> {
        self.actif.and_then(|id| self.trouver(id)).map(|o| o.fil)
    }

    fn onglet_mut(&mut self, id: TabId) -> Option<&mut Onglet> {
        self.session.onglets.iter_mut().find(|o| o.id == id)
    }

    fn fil_mut(&mut self, id: ThreadId) -> Option<&mut Fil> {
        self.session.fils.iter_mut().find(|f| f.id == id)
    }

    fn prochain_id_onglet(&mut self) -> TabId {
        let id = self.session.prochain_onglet.max(1);
        self.session.prochain_onglet = id + 1;
        id
    }

    fn prochain_id_fil(&mut self) -> ThreadId {
        let id = self.session.prochain_fil.max(1);
        self.session.prochain_fil = id + 1;
        id
    }

}

/// Amorce des surfaces d'interface : remonte les erreurs JavaScript a l'hote.
/// Sans cela, une interface cassee est un ecran noir et muet — constate une fois de trop.
const AMORCE_UI: &str = r#"(() => {
  const envoi = (o) => { try { window.ipc && window.ipc.postMessage(JSON.stringify(o)); } catch (e) {} };
  window.addEventListener('error', (e) => {
    envoi({ m: 'erreurUi', message: String((e && e.message) || 'erreur inconnue'), source: String((e && e.filename) || ''), ligne: (e && e.lineno) || 0 });
  });
  window.addEventListener('unhandledrejection', (e) => {
    envoi({ m: 'erreurUi', message: 'promesse rejetee : ' + String((e && e.reason) || ''), source: '', ligne: 0 });
  });
})();"#;

/// Neutralise `window.close()` dans le panneau de droite.
///
/// wry branche `WindowCloseRequested` sur `DestroyWindow(hwnd)` (wry 0.57, `webview2/mod.rs`,
/// `attach_handlers`, commentaire « Close container HWND when `window.close` is called in JS »).
/// Une page qui appelle `window.close()` detruit donc la fenetre conteneur de sa webview : le
/// controleur WebView2 est mort, et **tout `Navigate` ulterieur est refuse avec
/// `ERROR_INVALID_STATE (0x8007139F)`** — sans retour possible, la webview n'existant plus.
///
/// Mesure du 2026-12-03 sur le vrai binaire (`outils/eprouver-panneau-extension.mjs`) : la popup
/// de Bitwarden appelle `window.close()` (present 3 fois dans `popup/main.js`), et le panneau
/// devient alors muet jusqu'au redemarrage de Trame. C'est le « Impossible d'ouvrir l'interface de
/// l'extension » signale par Clement, par intermittence, selon ce qu'il fait dans le panneau.
///
/// Le panneau de Trame n'est pas une fenetre de navigateur : fermer la page n'y a pas de sens,
/// et garder la page ouverte ne prive de rien (les flux qui ferment la popup ouvrent leur propre
/// fenetre, que `fenetre_extension` accepte deja).
const SANS_FERMETURE: &str = r#"(() => {
  try {
    window.close = function () {};
  } catch (e) {}
})();"#;

/// `chrome.tabs.query` rendu conforme dans la fenetre d'une extension : l'onglet affiche, et non la
/// fenetre elle-meme (`ui/onglet-extension.js`, message `ongletActif`).
const ONGLET_EXTENSION_JS: &str = include_str!("../ui/onglet-extension.js");

/// Selecteur intelligent du zappeur (molette = bloc parent, semblables, menu de choix).
/// Le script vit dans `ui/zap-choisir.js`, embarque a la compilation.
const SELECTEUR_JS: &str = include_str!("../ui/zap-choisir.js");
/// Script vivant du zappeur : regles a condition de texte et comptage (`ui/zap-vivant.js`).
/// C'est une expression de fonction, appelee avec les regles du domaine.
const ZAP_VIVANT_JS: &str = include_str!("../ui/zap-vivant.js");

/// Amorce installee dans chaque onglet : raccourcis clavier et position de lecture.
/// Ecrite en JS minimal, sans dependance : elle tourne sur chaque page, y compris hostiles.
/// Raccourcis clavier, joues dans chaque page. Le script vit dans `ui/raccourcis.js` :
/// il est embarque a la compilation et teste par `outils/tester-ui.mjs` (vraies frappes).
const RACCOURCIS: &str = include_str!("../ui/raccourcis.js");

/// Mesure de la largeur des pages, pour l'ajustement automatique (`app/ajuster.rs`).
const AJUSTER: &str = include_str!("../ui/ajuster.js");

/// Le popup d'annonce d'une mise a jour, injecte dans l'onglet actif.
///
/// Pourquoi pas une fenetre a part : Trame n'en cree aucune (une seule `WindowBuilder`, celle de
/// la fenetre principale, dans `main.rs`). Un onglet ou un panneau se manque ; un cadre pose
/// au-dessus de la page, non. Les deux boutons passent par le pont des pages, deja eprouve par
/// la pastille video.
const POPUP_MAJ: &str = r#"(function () {
  // La teinte de Trame, posee par Rust (src/teinte.rs) a l'injection.
  var T = __TRAME_TEINTE__;
  // Jeton de ce lancement (src/jeton.rs) : seul un vrai clic sur ces boutons agit. Il reste dans
  // cette fermeture ; les boutons ecoutent par addEventListener (pas de `onclick` que la page
  // pourrait lire ou appeler).
  var J = '__TRAME_JETON__';
  var id = 'trame-popup-maj';
  var ancien = document.getElementById(id);
  if (ancien) ancien.remove();
  var boite = document.createElement('div');
  boite.id = id;
  boite.setAttribute('style', 'position:fixed;z-index:2147483647;right:22px;bottom:22px;width:340px;padding:18px 20px;border-radius:14px;background:' + T.surface + ';color:' + T.texte + ';font:14px system-ui;box-shadow:0 18px 50px rgba(0,0,0,.6);border:1px solid rgba(' + T.rgb + ',.35)');
  var titre = document.createElement('div');
  titre.textContent = 'Une nouvelle version de Trame est disponible';
  titre.setAttribute('style', 'font-weight:600;font-size:14.5px;margin-bottom:7px;line-height:1.3');
  var detail = document.createElement('div');
  detail.textContent = 'Trame __VERSION__  ·  installée : __ACTUELLE__';
  detail.setAttribute('style', 'font-size:12.5px;color:#9fb0c9;margin-bottom:15px');
  // Ce que la mise a jour apporte : une ligne par version, tiree des notes GitHub
  // (`src/nouveautes.rs`). Au-dela de 4 versions, les plus recentes et « … et N autres ».
  var resume = __RESUME__;
  var liste = null;
  if (resume.length) {
    detail.style.marginBottom = '8px';
    liste = document.createElement('ul');
    liste.setAttribute('style', 'margin:0 0 14px;padding-left:18px;font-size:12.5px;line-height:1.45;color:#cfd8e6');
    resume.slice(0, 4).forEach(function (r) {
      var li = document.createElement('li');
      li.setAttribute('style', 'margin:3px 0');
      var b = document.createElement('b');
      b.textContent = r[0];
      li.appendChild(b);
      li.appendChild(document.createTextNode(' — ' + r[1]));
      liste.appendChild(li);
    });
    if (resume.length > 4) {
      var plus = document.createElement('li');
      plus.setAttribute('style', 'margin:3px 0;color:#9fb0c9;list-style:none');
      plus.textContent = '… et ' + (resume.length - 4) + ' autre(s)';
      liste.appendChild(plus);
    }
  }
  var rangee = document.createElement('div');
  rangee.setAttribute('style', 'display:flex;gap:10px;justify-content:flex-end');
  function bouton(texte, fond, encre, message) {
    var b = document.createElement('button');
    b.textContent = texte;
    b.setAttribute('style', 'padding:8px 15px;border-radius:9px;border:1px solid rgba(255,255,255,.18);background:' + fond + ';color:' + encre + ';font-size:13px;font-weight:600;cursor:pointer');
    b.addEventListener('click', function (e) {
      if (!e.isTrusted) return;
      boite.remove();
      try { window.__trame_signe(message, J); } catch (err) {}
    });
    rangee.appendChild(b);
  }
  if (resume.length) {
    // « Tout lire… » : la page Nouveautes (message signe, la boite reste ouverte).
    var lire = document.createElement('a');
    lire.textContent = 'Tout lire…';
    lire.href = '#';
    lire.setAttribute('style', 'margin-right:auto;align-self:center;font-size:12.5px;color:' + T.accent + ';text-decoration:none;cursor:pointer');
    lire.addEventListener('click', function (e) {
      e.preventDefault();
      if (!e.isTrusted) return;
      try { window.__trame_signe('nouveautesVoir', J); } catch (err) {}
    });
    rangee.appendChild(lire);
  }
  bouton('Plus tard', T.surface2, T.texte, 'majPlusTard');
  // Texte sombre sur l'accent : lisible sur le bleu comme sur l'ambre ou la menthe. Mais en teinte
  // « dynamique », l'accent est celui du SITE, parfois presque noir (GitHub) : le bouton principal
  // se fondait dans la boite (vu par Clement le 2026-11-27). Sous une clarte de 0,2 (le violet des teintes est a 0,34), il garde le
  // bleu de Trame.
  function clarte(hex) {
    var m = /^#?([0-9a-f]{6})$/i.exec(hex || '');
    if (!m) return 0;
    var n = parseInt(m[1], 16);
    var c = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map(function (v) {
      v /= 255;
      return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  }
  bouton('Installer', clarte(T.accent) >= 0.2 ? T.accent : '#60a5fa', '#0b0f17', 'majInstaller');
  boite.appendChild(titre);
  boite.appendChild(detail);
  if (liste) boite.appendChild(liste);
  boite.appendChild(rangee);
  (document.body || document.documentElement).appendChild(boite);
})();"#;

/// Le popup, avec les deux versions ecrites dedans.
///
/// `resume` : ce que la mise a jour apporte, une ligne par version (numero, titre), lu dans les
/// notes GitHub (variante 6 de `docs/maquettes/nouveautes.html`). Vide : la boite d'avant.
fn popup_maj(disponible: &str, actuelle: &str, resume: &[(String, String)], palette: &crate::teinte::Palette) -> String {
    // JSON, donc deja echappe pour une chaine JS ; `</` coupe pour ne jamais fermer un <script>.
    let resume = serde_json::to_string(resume).unwrap_or_else(|_| "[]".into()).replace("</", "<\\/");
    crate::jeton::poser(&crate::teinte::injecter(POPUP_MAJ, palette))
        .replace("__VERSION__", disponible)
        .replace("__ACTUELLE__", actuelle)
        .replace("__RESUME__", &resume)
}

/// Lance le setup d'une mise a jour, puis rallume Trame.
///
/// Pourquoi un fichier `.bat` plutot qu'une ligne `cmd /C` : la forme
/// `cmd /C start "" /wait "…" && start "…"` passee en UN argument a produit un
/// « Impossible de trouver "\\" » sur le poste de Clement (2026-11-23) — les guillemets se
/// melangent quand Rust echappe l'argument. Un fichier ecrit sur disque, lui, est lu tel quel.
///
/// L'installeur ferme Trame pour remplacer `trame.exe` : c'est ce script qui l'attend, puis qui
/// rallume le programme — sinon on reste devant un navigateur ferme.
fn lancer_installation(chemin_setup: &str) {
    use std::os::windows::process::CommandExt;
    let moi = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("trame.exe"));
    let bat = std::env::temp_dir().join("trame-mise-a-jour.bat");
    let contenu = format!(
        "@echo off\r\nstart \"\" /wait \"{}\" /SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /CURRENTUSER\r\nstart \"\" \"{}\"\r\n",
        chemin_setup,
        moi.display()
    );
    match std::fs::write(&bat, contenu) {
        Ok(()) => {
            // SANS_CONSOLE : sinon une fenetre « Invite de commande » s'ouvre au-dessus du
            // navigateur (constate par Clement le 2026-11-23). L'installeur, lui, est une
            // application fenetree : il garde sa fenetre de progression.
            let _ = std::process::Command::new("cmd")
                .args(["/C", bat.to_string_lossy().as_ref()])
                .creation_flags(crate::systeme::SANS_CONSOLE)
                .spawn();
        }
        Err(e) => alerte!("mise a jour : script d'installation impossible ({e})"),
    }
}

/// La couleur annoncee par une page est-elle une couleur CSS raisonnable ?
/// On ne l'injecte pas telle quelle dans le style de la coquille : une page ne doit pas pouvoir
/// y poser n'importe quoi.
fn couleur_valide(valeur: &str) -> bool {
    if valeur.is_empty() || valeur.len() > 32 {
        return false;
    }
    let forme = valeur.starts_with('#')
        || (valeur.starts_with("rgb(") && valeur.ends_with(')'))
        || (valeur.starts_with("rgba(") && valeur.ends_with(')'))
        || (valeur.starts_with("hsl(") && valeur.ends_with(')'));
    forme && valeur.chars().all(|c| c.is_ascii_hexdigit() || " #(),.%rgbahsl".contains(c))
}

/// Releve d'une page dont le premier chargement ne finit pas (`secours_chargement`) : etat du
/// document, service worker qui la controle, images et ressources par SITE seulement (le journal
/// peut partir dans un « Rapport pour Claude » : jamais d'adresse complete).
const RELEVE_BLOCAGE: &str = r#"(() => {
  const site = (u) => { try { return new URL(u, location.href).hostname; } catch (e) { return "?"; } };
  const compter = (liste) => { const n = {}; for (const s of liste) n[s] = (n[s] || 0) + 1;
    return Object.entries(n).sort((a, b) => b[1] - a[1]).slice(0, 6).map(([s, k]) => s + "×" + k).join(" "); };
  const imgs = [...document.images];
  const attente = imgs.filter((i) => !i.complete).map((i) => site(i.currentSrc || i.src));
  const cassees = imgs.filter((i) => i.complete && i.naturalWidth === 0 && (i.currentSrc || i.src)).map((i) => site(i.currentSrc || i.src));
  const sw = navigator.serviceWorker && navigator.serviceWorker.controller;
  const nav = performance.getEntriesByType("navigation")[0];
  return JSON.stringify({
    site: location.hostname,
    document: document.readyState,
    serviceWorker: sw ? site(sw.scriptURL) + " (" + sw.state + ")" : "aucun",
    reponseMs: nav ? Math.round(nav.responseEnd) : null,
    ressourcesFinies: performance.getEntriesByType("resource").length,
    images: imgs.length,
    imagesEnAttente: attente.length + (attente.length ? " : " + compter(attente) : ""),
    imagesCassees: cassees.length + (cassees.length ? " : " + compter(cassees) : ""),
    cadres: document.querySelectorAll("iframe").length
  });
})()"#;

/// Video flottante : pastille au survol d'une video, et Alt+P (`ui/incrustation.js`).
const INCRUSTATION: &str = include_str!("../ui/incrustation.js");

/// Une extension qui demande une vraie **fenetre** (`chrome.windows.create` avec une taille :
/// passkey de Bitwarden, « popout » d'un gestionnaire de mots de passe) doit l'obtenir. Ces
/// extensions suivent la fenetre creee (identifiant, fermeture par `window.close()`) : rouverte
/// en onglet, la session passkey de Bitwarden s'interrompait et la page restait blanche
/// (2026-11-22). On laisse alors WebView2 ouvrir sa fenetre, dans le meme profil.
/// Le reste (onglet demande par une extension) devient un onglet ; une page web qui demande une
/// fenetre avec une taille releve de `fenetre_de_page`.
/// WebView2 ne transmet pas toujours la taille demandee par `chrome.windows.create` (essai du
/// 2026-11-22 : passkey Bitwarden recue sans taille) : la marque `uilocation=popout` suffit.
fn fenetre_extension(url: &str, taille_demandee: bool) -> bool {
    let u = url.to_ascii_lowercase();
    u.starts_with("chrome-extension://") && (taille_demandee || u.contains("uilocation=popout"))
}

/// Une PAGE qui demande une fenetre avec une taille (`window.open(url, nom, "width=…,height=…")`)
/// veut une vraie fenetre surgissante, liee a elle : fenetre de connexion OAuth (« Connect » d'une
/// connexion LinkedIn dans n8n, « Se connecter avec Google »…), selecteur de fichiers d'un service.
/// La page garde la fenetre rendue par `window.open` et attend que la fenetre de connexion lui
/// reponde par `window.opener.postMessage(…)` puis se ferme. Transformee en onglet (ou en
/// navigation de l'onglet d'origine, `NouvelleFenetre`), la demande etait refusee : `window.open`
/// rendait `null`, n8n affichait « Sign-in window was blocked » (2026-12-06), et la page de
/// connexion n'avait plus d'`opener` a qui renvoyer le resultat.
///
/// On laisse donc WebView2 ouvrir sa fenetre, dans le meme profil (cookies de session compris),
/// comme pour un POST vers une fenetre (`fenetre_post`). Sans taille (`target=_blank`, `window.open`
/// d'un simple lien) rien ne change : decision de la 0.4.97, prise au clic par `ui/raccourcis.js`.
/// Une adresse vide (`window.open("", nom, "width=…")`, que la page remplit ensuite) est une
/// fenetre de connexion aussi. Les autres schemas (`javascript:`, `data:`, `file:`…) restent refuses.
/// Une fenetre demandee sans taille par la page `adresse_onglet` vers `url` part-elle vers un
/// autre site ? Alors c'est une fenetre surgissante (pub « popunder » le plus souvent) : on ne
/// remplace pas la page par elle. Meme site (ou page sans site, comme les pages internes ou un
/// `file://`) : rien ne change, la fenetre s'ouvre dans l'onglet.
fn surgissante_autre_site(adresse_onglet: &str, url: &str) -> bool {
    let est_web = |u: &str| u.starts_with("http://") || u.starts_with("https://");
    if !est_web(adresse_onglet) || !est_web(url) || adresse_onglet.contains("trame.localhost") {
        return false;
    }
    let (a, b) = (urls::domaine_enregistrable(adresse_onglet), urls::domaine_enregistrable(url));
    !a.is_empty() && !b.is_empty() && a != b
}

fn fenetre_de_page(url: &str, taille_demandee: bool) -> bool {
    if !taille_demandee {
        return false;
    }
    let u = url.trim().to_ascii_lowercase();
    u.is_empty() || u == "about:blank" || u.starts_with("https://") || u.starts_with("http://")
}

/// Une fenetre vers un domaine QUE L'UTILISATEUR a autorise (2026-12-13) : une extension qui
/// ouvre une fenetre depuis la page est indistinguable d'un popunder pour WebView2 — la demande ne
/// porte pas son origine —, donc c'est lui qui l'autorise une fois, depuis le toast, et le domaine
/// retenu passe ensuite.
fn fenetre_autorisee(
    url: &str,
    autorisees: &std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
) -> bool {
    let site = urls::domaine_enregistrable(url);
    if site.is_empty() {
        return false;
    }
    autorisees.lock().map(|s| s.contains(&site)).unwrap_or(false)
}

/// Une fenetre web demandee juste apres un geste adresse a une extension (`geste_extension`) ?
fn fenetre_geste_extension(
    url: &str,
    geste: &std::sync::Arc<std::sync::Mutex<Option<(std::time::Instant, std::time::Duration)>>>,
) -> bool {
    let u = url.trim().to_ascii_lowercase();
    if !(u.starts_with("https://") || u.starts_with("http://")) {
        return false;
    }
    geste
        .lock()
        .ok()
        .and_then(|g| *g)
        .is_some_and(|(quand, duree)| quand.elapsed() <= duree)
}

impl App {
    /// Note un geste adresse a une extension : ses fenetres passent pendant `duree`.
    pub(super) fn noter_geste_extension(&self, duree: std::time::Duration) {
        if let Ok(mut g) = self.geste_extension.lock() {
            *g = Some((std::time::Instant::now(), duree));
        }
    }
}

/// Formulaires POST qui demandent une fenetre : temoin pose par `ui/fenetres-post.js`.
const FENETRES_POST: &str = include_str!("../ui/fenetres-post.js");

/// Une fenetre demandee par un formulaire POST ? `Some(geste)` si oui (`geste` : envoye juste
/// apres un clic ou une touche), `None` pour toute autre demande. Le temoin est un fragment
/// (`#trame-fenetre-post[-geste]`), jamais envoye au serveur.
///
/// Une telle fenetre ne doit JAMAIS devenir une navigation de l'onglet d'origine : ce serait un
/// GET sans les donnees. Paiement Cofidis du 2026-12-02 : le « 3-D Secure Method » de la banque
/// a remplace la page de paiement par une erreur JSON. On accorde donc TOUJOURS la fenetre, avec
/// ou sans geste : mesure du 2026-12-02 sur Chrome 158 (fenetre visible ET `--headless=new`,
/// banc `outils/mesurer-chrome-3ds.mjs`), Chrome envoie le POST dans les deux cas — son bloqueur
/// de fenetres ne s'applique pas aux formulaires. Le geste n'est donc qu'une indication de
/// journal, pas une condition.
///
/// Cas connu, commun a Chrome et a Trame (mesure du 2026-12-02) : quand un cadre d'un AUTRE site
/// poste vers une cible nommee de la page du marchand, Chromium ne resout pas la cible et demande
/// une fenetre. Comme on l'accorde, le POST n'est plus perdu — Chrome, lui, n'envoie rien dans
/// cette configuration de banc (adresses de bouclage).
fn fenetre_post(url: &str) -> Option<bool> {
    match url.rsplit_once('#')?.1 {
        "trame-fenetre-post" => Some(false),
        "trame-fenetre-post-geste" => Some(true),
        _ => None,
    }
}

/// La petite barre du coup d'oeil, injectee dans l'apercu.
const APERCU: &str = include_str!("../ui/apercu.js");

/// Navigue `w` vers `url`. wry ne reecrit `trame://localhost/x` en `http://trame.localhost/x`
/// que dans `with_url` : `load_url` passe l'adresse telle quelle a WebView2, qui ignore alors
/// le schema `trame:` (l'onglet prenait le nom « Reglages » mais gardait la page d'accueil).
fn charger(w: &WebView, url: &str) -> wry::Result<()> {
    w.load_url(&adresse_moteur(url))
}

/// Première navigation d'une page fraîchement créée : elle **remplace** l'entrée `about:blank`
/// de la création au lieu de s'y ajouter.
///
/// Sans cela, l'onglet garde une page blanche derrière lui : le bouton Retour est actif dès
/// l'ouverture, et un retour y ramène (constat de Clément, 2026-11-26 : ouvrir un raccourci
/// YouTube, revenir sur l'accueil, revenir encore → `about:blank`). `location.replace` ne laisse
/// aucune entrée derrière lui, donc l'historique commence à la vraie page.
fn remplacer_entree(w: &WebView, url: &str) -> wry::Result<()> {
    // `serde_json` produit une chaîne JavaScript valide (guillemets et échappements compris).
    let cible = serde_json::to_string(&adresse_moteur(url)).unwrap_or_else(|_| "\"about:blank\"".to_string());
    w.evaluate_script(&format!("location.replace({cible});"))
}

/// Forme que WebView2 comprend pour une page interne : `http://trame.localhost/...`.
fn adresse_moteur(url: &str) -> String {
    match url.strip_prefix("trame://localhost") {
        Some(reste) if reste.is_empty() || reste.starts_with('/') => {
            format!("http://trame.localhost{}", if reste.is_empty() { "/" } else { reste })
        }
        _ => url.to_string(),
    }
}

/// Messages d'une page web qui AGISSENT sur Trame : ils ne passent que s'ils portent le jeton de
/// ce lancement (`src/jeton.rs`), donc s'ils viennent d'un script que Trame a pose lui-meme.
const SIGNES: [&str; 9] = [
    "nouveautesVoir",
    "raccourci",
    "lienACote",
    "coupDoeil",
    "majInstaller",
    "majPlusTard",
    "astuceFaire",
    "astuceVue",
    "astucesCouper",
];

/// Ce qu'un message a le droit de faire, selon sa provenance.
///
/// Les surfaces d'interface et les pages internes de Trame commandent tout. Une page web
/// (onglet distant ou apercu) n'a droit qu'aux messages de ses scripts, et a ceux qui agissent
/// sur Trame seulement avec le jeton (revue de securite du 2026-12-06 : un site ouvrait les
/// reglages, fermait l'onglet affiche ou lancait la mise a jour en imitant ces scripts).
/// Une page etrangere affichee dans une surface de Trame (fenetre d'extension du panneau de droite)
/// ne porte aucun de ces scripts : seule la question de `ui/onglet-extension.js` lui est ouverte.
#[derive(Clone, Copy, Debug, Default)]
struct Droits {
    apercu: bool,
    distant: bool,
    /// Rail, barre, vue ou panneau de droite, par opposition a un onglet ou a l'apercu.
    surface: bool,
    extension: bool,
    signe: bool,
    maj_proposee: bool,
    astuce_affichee: bool,
}

impl Droits {
    fn autorise(&self, m: &str) -> bool {
        if self.distant && self.surface {
            return self.extension && m == "ongletActif";
        }
        match m {
            // Remontees de ses propres scripts : position de lecture, stockage d'extension
            // (cloisonne par site), teinte (validee), zappeur, pastille video.
            "extCall" | "defilement" | "pret" | "hello" | "clicPage" | "zapChoisi" | "zapChoixFini" | "zapCompte" | "flottant"
            | "couleur" => !self.apercu,
            // Mesure de `ui/ajuster.js` : au pire, une page se dézoome elle-même entre 67 et 100 %.
            "largeurPage" => !self.apercu,
            // Gestes de l'utilisateur relayes par `ui/raccourcis.js`.
            "raccourci" | "lienACote" | "coupDoeil" => !self.apercu && (!self.distant || self.signe),
            // L'apercu n'a droit qu'a ses deux boutons.
            "apercuOuvrir" | "apercuFermer" => true,
            // Boutons du popup de mise a jour, et seulement tant qu'une mise a jour est proposee :
            // l'installation ne peut viser que le setup publie dans la fiche.
            "majInstaller" | "majPlusTard" if self.distant => self.signe && self.maj_proposee,
            // « Voir les nouveautes » de la carte d'apres mise a jour et du popup : ouvre une page
            // interne en lecture, rien d'autre — le jeton suffit.
            "nouveautesVoir" if self.distant => self.signe && !self.apercu,
            // Boutons d'une astuce, et seulement tant qu'elle est affichee.
            "astuceFaire" | "astuceVue" | "astucesCouper" if self.distant => self.signe && self.astuce_affichee,
            _ => !self.distant,
        }
    }
}

/// Une page servie par Trame elle-meme, sous l'une ou l'autre forme de son adresse.
fn page_de_trame(url: &str) -> bool {
    retranscrire_interne(url).starts_with("trame://localhost/")
}

/// wry reecrit les URL du protocole personnalise sous Windows. On revient a la forme
/// `trame://localhost/...` pour que les pages internes restent reconnaissables.
fn retranscrire_interne(url: &str) -> String {
    for prefixe in ["http://trame.localhost/", "https://trame.localhost/"] {
        if let Some(reste) = url.strip_prefix(prefixe) {
            return format!("trame://localhost/{reste}");
        }
    }
    if url == "http://trame.localhost" || url == "https://trame.localhost" {
        return "trame://localhost/".to_string();
    }
    url.to_string()
}

/// Cherche les extensions installees dans les navigateurs Chromium de la machine.
///
/// C'est le raccourci honnete quand le Chrome Web Store ne peut pas installer ici : une
/// extension deja installee dans Chrome est un dossier decompresse, exactement ce que
/// WebView2 sait charger.
fn scanner_navigateurs(extensions_chrome: &Path) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let Some(local) = dirs::data_local_dir() else {
        return out;
    };
    let racines = [
        ("Chrome", local.join("Google/Chrome/User Data")),
        ("Edge", local.join("Microsoft/Edge/User Data")),
        ("Brave", local.join("BraveSoftware/Brave-Browser/User Data")),
    ];
    for (navigateur, racine) in racines {
        let Ok(profils) = std::fs::read_dir(&racine) else { continue };
        for profil in profils.flatten() {
            let dossier_ext = profil.path().join("Extensions");
            if !dossier_ext.is_dir() {
                continue;
            }
            let Ok(identifiants) = std::fs::read_dir(&dossier_ext) else { continue };
            for identifiant in identifiants.flatten() {
                if !identifiant.path().is_dir() {
                    continue;
                }
                let Ok(versions) = std::fs::read_dir(identifiant.path()) else { continue };
                let mut versions: Vec<std::path::PathBuf> = versions
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                versions.sort();
                let Some(version) = versions.last() else { continue };
                let Ok(texte) = std::fs::read_to_string(version.join("manifest.json")) else {
                    continue;
                };
                let Ok(manifeste) = serde_json::from_str::<Value>(&texte) else { continue };
                let id = identifiant.file_name().to_string_lossy().to_string();
                let nom = extensions_chrome::nom_extension_chrome(&manifeste, version);
                if nom.trim().is_empty() {
                    continue;
                }
                out.push(json!({
                    "id": id,
                    "nom": nom,
                    "version": manifeste["version"].as_str().unwrap_or("").to_string(),
                    "chemin": version.display().to_string(),
                    "profil": profil.file_name().to_string_lossy().to_string(),
                    "navigateur": navigateur,
                    "installe": extensions_chrome.join(&id).exists(),
                }));
            }
        }
    }
    out.sort_by(|a, b| {
        a["nom"].as_str().unwrap_or("").to_lowercase().cmp(&b["nom"].as_str().unwrap_or("").to_lowercase())
    });
    out
}

/// Point d'entree du fil de mesure : renvoie le budget memoire au coeur.
pub fn mesurer_memoire(pid: u32) -> probe::Mesure {
    probe::mesurer(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_page_interne_est_chargee_sous_la_forme_de_webview2() {
        assert_eq!(adresse_moteur(PAGE_REGLAGES), "http://trame.localhost/reglages.html");
        assert_eq!(adresse_moteur("trame://localhost/"), "http://trame.localhost/");
        assert_eq!(adresse_moteur("trame://localhost"), "http://trame.localhost/");
        assert_eq!(adresse_moteur("https://exemple.fr/"), "https://exemple.fr/");
        assert_eq!(adresse_moteur("trame://localhostile/x"), "trame://localhostile/x");
        assert_eq!(retranscrire_interne(&adresse_moteur(PAGE_REGLAGES)), PAGE_REGLAGES);
    }

    #[test]
    fn fenetre_extension_seulement_pour_une_popup_d_extension() {
        let bw = "chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup/index.html?uilocation=popout&singleActionPopout=vault_Fido2Popout#/fido2?sessionId=x";
        assert!(fenetre_extension(bw, true));
        // WebView2 peut omettre la taille : la marque popout suffit
        assert!(fenetre_extension(bw, false));
        // page d'extension ordinaire sans taille : un onglet, comme avant
        assert!(!fenetre_extension("chrome-extension://abc/options.html", false));
        // une page web qui ouvre une popup reste un onglet
        assert!(!fenetre_extension("https://accounts.google.com/x", true));
    }

    #[test]
    fn fenetre_de_page_seulement_avec_une_taille() {
        // « Connect » de n8n : window.open(url, "OAuth Authorization", "…width=500,height=700")
        assert!(fenetre_de_page("https://www.linkedin.com/oauth/v2/authorization?x=1", true));
        assert!(fenetre_de_page("http://127.0.0.1:5678/rest/oauth2-credential/auth", true));
        // fenetre ouverte vide, que la page remplit ensuite
        assert!(fenetre_de_page("", true));
        assert!(fenetre_de_page("about:blank", true));
        // lien ordinaire (target=_blank, sans taille) : decision de la 0.4.97, inchangee
        assert!(!fenetre_de_page("https://exemple.fr/article", false));
        assert!(!fenetre_de_page("", false));
        // jamais un autre schema
        assert!(!fenetre_de_page("javascript:alert(1)", true));
        assert!(!fenetre_de_page("data:text/html,x", true));
        assert!(!fenetre_de_page("file:///C:/x", true));
    }

    #[test]
    fn surgissante_vers_un_autre_site_seulement() {
        let episode = "https://anime-sama.to/catalogue/x/saison2/vostfr/";
        // pub « popunder » du lecteur VOE (2026-12-07) : bloquée
        assert!(surgissante_autre_site(episode, "https://untiedsleepoffattorney.com/5/461ecd?psid=1"));
        // même site, sous-domaine compris : s'ouvre dans l'onglet comme avant
        assert!(!surgissante_autre_site(episode, "https://anime-sama.to/catalogue/y/"));
        assert!(!surgissante_autre_site("https://www.google.com/search?q=x", "https://news.google.com/"));
        // pages internes, file:// : pas de site, rien ne change
        assert!(!surgissante_autre_site("http://trame.localhost/newtab.html", "https://exemple.fr/"));
        assert!(!surgissante_autre_site("file:///C:/page.html", "https://exemple.fr/"));
        assert!(!surgissante_autre_site(episode, "javascript:void(0)"));
    }

    #[test]
    fn fenetre_post_lit_le_temoin_du_formulaire() {
        let acs = "https://acs.exemple.com/methodUrl/threedsmethod/30006";
        assert_eq!(fenetre_post(&format!("{acs}#trame-fenetre-post")), Some(false));
        assert_eq!(fenetre_post(&format!("{acs}#trame-fenetre-post-geste")), Some(true));
        // window.open ordinaire, ou fragment d'un site : comportement d'avant
        assert_eq!(fenetre_post(acs), None);
        assert_eq!(fenetre_post("https://exemple.fr/#trame-fenetre-postal"), None);
        assert!(!FENETRES_POST.trim().is_empty());
    }

    #[test]
    fn l_amorce_des_raccourcis_est_du_javascript_non_vide() {
        assert!(RACCOURCIS.contains("keydown"));
        assert!(RACCOURCIS.len() > 200);
        assert!(INCRUSTATION.contains("requestPictureInPicture"));
        // YouTube impose les Trusted Types : une affectation HTML ferait echouer le script.
        assert!(!INCRUSTATION.contains("innerHTML"));
    }

    #[test]
    fn la_sonde_d_etat_d_extension_lit_les_deux_sens() {
        assert_eq!(analyser_sonde_etat("nuit-douce"), Some(("nuit-douce".into(), true)));
        assert_eq!(analyser_sonde_etat("nuit-douce=on"), Some(("nuit-douce".into(), true)));
        assert_eq!(analyser_sonde_etat("nuit-douce=off"), Some(("nuit-douce".into(), false)));
        assert_eq!(analyser_sonde_etat("nuit-douce=0"), Some(("nuit-douce".into(), false)));
        assert_eq!(analyser_sonde_etat("  "), None, "une sonde vide ne vise rien");
        assert_eq!(analyser_sonde_etat("=off"), None, "sans identifiant, rien a allumer");
    }

    #[test]
    fn le_sort_d_un_telechargement_depend_du_magasin_et_du_paquet() {
        let dossier = std::env::temp_dir().join(format!("trame-suite-tel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        let paquet = dossier.join("paquet.crx");
        // CRX3 minimal, sans en-tete utile (16 octets d'en-tete nuls + un ZIP factice).
        let mut crx = b"Cr24".to_vec();
        crx.extend_from_slice(&3u32.to_le_bytes());
        crx.extend_from_slice(&16u32.to_le_bytes());
        crx.extend_from_slice(&[0u8; 16]);
        crx.extend_from_slice(b"PK\x03\x04zip");
        std::fs::write(&paquet, &crx).unwrap();
        let image = dossier.join("photo.jpg");
        std::fs::write(&image, b"\xFF\xD8\xFF\xE0photo").unwrap();

        let magasin = "https://clients2.googleusercontent.com/crx/blobs/abc";
        let refus = "https://permanently-removed.invalid/?response=redirect&x=id%3Deimadpbcbfnmbkopoojfekhnkhdbieeh%26uc";

        // Un paquet arrive du magasin : on l'installe.
        assert_eq!(
            suite_telechargement(magasin, Some(&paquet), true),
            SuiteTelechargement::InstallerPaquet
        );
        // Le magasin a redirige : l'identifiant est dans l'URL, on reprend par la.
        assert_eq!(
            suite_telechargement(refus, None, false),
            SuiteTelechargement::InstallerIdentifiant("eimadpbcbfnmbkopoojfekhnkhdbieeh".into())
        );
        // Une photo servie par le meme CDN reste un telechargement.
        assert_eq!(
            suite_telechargement(magasin, Some(&image), true),
            SuiteTelechargement::Ordinaire
        );
        // Un `.crx` venu d'ailleurs n'est PAS installe en silence.
        assert_eq!(
            suite_telechargement("https://exemple.fr/mon-extension.crx", Some(&paquet), true),
            SuiteTelechargement::Ordinaire
        );
        // Un telechargement du magasin sans identifiant ni paquet : rien a installer.
        assert_eq!(
            suite_telechargement("https://clients2.googleusercontent.com/fichier.bin", None, false),
            SuiteTelechargement::Ordinaire
        );
        let _ = std::fs::remove_dir_all(&dossier);
    }

    /// Sous tunnel : le proxy ET le verrou de WebRTC (sinon la vraie adresse fuit par STUN).
    #[test]
    fn sous_tunnel_webrtc_ne_sort_pas_a_cote_du_proxy() {
        let a = arguments_navigateur_tunnel(51234);
        assert!(a.contains("--proxy-server=socks5://127.0.0.1:51234"));
        assert!(a.contains(" --webrtc-ip-handling-policy=disable_non_proxied_udp"), "le nom que WebView2 écoute");
        assert!(!a.contains("--force-webrtc"), "le nom de Chrome est ignoré par WebView2");
        assert!(a.contains("msSmartScreenProtection"), "les arguments par défaut de wry restent");
        assert!(a.contains("--disable-direct-composition-video-overlays"), "même sous tunnel : pas de curseur figé sur la vidéo");
    }

    /// Sans tunnel aussi : les arguments de wry, plus la vidéo sans couche matérielle.
    #[test]
    fn un_message_d_erreur_enregistre_comme_dossier_est_oublie() {
        let mut r = Reglages::default();
        r.dossier_sauvegardes = "+ FullyQualifiedErrorId : PropertyAssignmentException".into();
        r.dossier_telechargements = "D:\\Telechargements".into();
        assert!(r.oublier_dossiers_invalides());
        assert_eq!(r.dossier_sauvegardes, "");
        assert_eq!(r.dossier_telechargements, "D:\\Telechargements", "un vrai chemin reste");
        assert!(!r.oublier_dossiers_invalides(), "rien à refaire");
    }

    #[test]
    fn l_acceleration_coupee_ajoute_disable_gpu_et_garde_le_reste() {
        let avec = avec_acceleration(ARGUMENTS_NAVIGATEUR.to_string(), true);
        assert_eq!(avec, ARGUMENTS_NAVIGATEUR, "allumée : arguments inchangés");
        let sans = avec_acceleration(arguments_navigateur_tunnel(51234), false);
        assert!(sans.ends_with(" --disable-gpu"));
        assert!(sans.contains("--proxy-server=socks5://127.0.0.1:51234"), "le tunnel reste");
        assert!(sans.contains("--disable-direct-composition-video-overlays"));
        let r: Reglages = serde_json::from_str("{}").unwrap();
        assert!(r.acceleration_materielle, "allumée par défaut, même pour un ancien profil");
    }

    #[test]
    fn la_video_plein_ecran_n_a_pas_de_couche_materielle() {
        assert!(ARGUMENTS_NAVIGATEUR.contains("--disable-direct-composition-video-overlays"));
        assert!(ARGUMENTS_NAVIGATEUR.contains("msWebOOUI,msPdfOOUI,msSmartScreenProtection"));
    }

    #[test]
    fn le_zoom_reste_dans_des_bornes_utiles() {
        assert_eq!(zoom_borne(1.0), 1.0);
        assert_eq!(zoom_borne(0.1), ZOOM_MIN, "on ne descend pas sous 50 %");
        assert_eq!(zoom_borne(9.0), ZOOM_MAX, "on ne monte pas au-dela de 200 %");
        assert_eq!(zoom_borne(f64::NAN), 1.0, "une valeur absurde revient a la normale");
        assert_eq!(zoom_borne(f64::INFINITY), 1.0, "l'infini n'est pas un zoom : 100 %");
        // Arrondi au dixieme : le facteur est affiche en pourcentage entier.
        assert_eq!(zoom_borne(1.234), 1.2);
    }

    #[test]
    fn le_zoom_avance_par_pas_de_dix_pour_cent() {
        assert_eq!(zoom_suivant(1.0, 1), 1.1);
        assert_eq!(zoom_suivant(1.0, -1), 0.9);
        assert_eq!(zoom_suivant(2.0, 1), 2.0, "plafond atteint");
        assert_eq!(zoom_suivant(0.5, -1), 0.5, "plancher atteint");
        // Trois crans depuis 1.0 puis retour : on doit revenir exactement a 1.0.
        let mut f = 1.0;
        for _ in 0..3 {
            f = zoom_suivant(f, 1);
        }
        assert_eq!(f, 1.3);
        for _ in 0..3 {
            f = zoom_suivant(f, -1);
        }
        assert_eq!(f, 1.0, "aucune derive apres un aller-retour");
    }

    #[test]
    fn un_telechargement_ne_remplace_jamais_un_fichier_existant() {
        let dossier = std::env::temp_dir().join(format!("trame-tel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dossier);
        let premier = nom_libre(&dossier, "rapport.pdf");
        assert_eq!(
            premier.file_name().unwrap().to_string_lossy(),
            "rapport.pdf"
        );
        std::fs::write(&premier, b"x").unwrap();
        let second = nom_libre(&dossier, "rapport.pdf");
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            "rapport (2).pdf"
        );
        std::fs::write(&second, b"x").unwrap();
        let troisieme = nom_libre(&dossier, "rapport.pdf");
        assert_eq!(
            troisieme.file_name().unwrap().to_string_lossy(),
            "rapport (3).pdf"
        );
        // Un nom sans extension garde son nom, et le dossier est cree au besoin.
        let sans = nom_libre(&dossier, "photo");
        assert_eq!(sans.file_name().unwrap().to_string_lossy(), "photo");
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn la_recherche_dans_la_page_est_du_javascript_autonome() {
        // Le script est injecte tel quel dans la page : il doit etre une expression
        // immediate, sans dependance a Trame, et refermer la barre sur Echap.
        assert!(RECHERCHE_PAGE.contains("trame-recherche"));
        // Popup de mise a jour, coup d'oeil, recherche et selecteur de Zap : tous attendent la
        // palette, et la recoivent remplie (aucun `__TRAME_TEINTE__` ne doit fuir dans une page).
        for script in [POPUP_MAJ, APERCU, RECHERCHE_PAGE, SELECTEUR_JS, INCRUSTATION] {
            assert!(script.contains("__TRAME_TEINTE__"), "un script pose dans les pages ignore la teinte");
        }
        let ambre = crate::teinte::palette("ambre", None);
        let popup = popup_maj("9.9.9", "0.4.43", &[], &ambre);
        assert!(popup.contains("var resume = [];"), "sans notes : la boite d'avant");
        let avec = popup_maj("9.9.9", "0.4.43", &[("9.9.9".into(), "titre </script> « x »".into())], &ambre);
        assert!(avec.contains(r#"[["9.9.9","titre <\/script> « x »"]]"#), "resume pose en JSON, sans fermer de balise");
        assert!(avec.contains("nouveautesVoir"));
        assert!(popup.contains("\"accent\":\"#fbbf24\"") && popup.contains("T.accent"), "le bouton Installer prend l'accent");
        assert!(!popup.contains("__TRAME_TEINTE__") && !popup.contains("#2563eb"));
        assert!(popup.contains("Trame 9.9.9"));
        assert!(RECHERCHE_PAGE.contains("Escape"));
        assert!(RECHERCHE_PAGE.contains("window.find"));
        // Commentaire d'en-tete admis, mais le script doit etre une expression immediate :
        // sans cela, `evaluate_script` l'evaluerait sans jamais l'executer.
        assert!(RECHERCHE_PAGE.contains("(() =>"));
        assert!(RECHERCHE_PAGE.trim_end().ends_with("})();"));
    }

    #[test]
    fn un_onglet_distant_ne_peut_pas_commander() {
        // La vraie regle (`Droits`), sans instancier de fenetre.
        let surface = Droits::default();
        let page = Droits { distant: true, ..Droits::default() };
        let page_signee = Droits { distant: true, signe: true, ..Droits::default() };
        assert!(surface.autorise("naviguer"));
        assert!(surface.autorise("raccourci"), "la barre et le rail n'ont pas de jeton a montrer");
        assert!(!page.autorise("naviguer"));
        assert!(!page_signee.autorise("naviguer"), "le jeton n'ouvre pas les commandes");
        assert!(page.autorise("extCall"));
        // Revue du 2026-12-06 : sans jeton, une page ne declenche plus rien de Trame.
        for m in SIGNES {
            assert!(!page.autorise(m), "{m} sans jeton doit etre refuse");
        }
        for m in ["raccourci", "lienACote", "coupDoeil"] {
            assert!(page_signee.autorise(m), "{m} signe vient de ui/raccourcis.js");
        }
        // Le popup ne vaut que tant qu'une mise a jour est proposee, et l'astuce qu'affichee.
        assert!(!page_signee.autorise("majInstaller"));
        assert!(Droits { maj_proposee: true, ..page_signee }.autorise("majInstaller"));
        assert!(!Droits { maj_proposee: true, ..page }.autorise("majInstaller"));
        assert!(!page_signee.autorise("astuceFaire"));
        assert!(Droits { astuce_affichee: true, ..page_signee }.autorise("astuceFaire"));
        // L'apercu : ses deux boutons, rien d'autre, meme signe.
        let apercu = Droits { apercu: true, distant: true, signe: true, ..Droits::default() };
        assert!(apercu.autorise("apercuFermer"));
        assert!(!apercu.autorise("raccourci") && !apercu.autorise("extCall"));
        // Une page interne de Trame (reglages) garde ses boutons sans jeton.
        assert!(surface.autorise("majInstaller"));
    }

    #[test]
    fn le_panneau_n_obeit_qu_aux_pages_de_trame() {
        for url in ["http://trame.localhost/zap.html", "trame://localhost/favoris.html"] {
            assert!(page_de_trame(url), "{url}");
        }
        for url in ["chrome-extension://abc/popup.html", "https://trame.localhost.evil.com/", "http://trame.localhost@evil.com/", ""] {
            assert!(!page_de_trame(url), "{url}");
        }
        let interne = Droits { surface: true, ..Droits::default() };
        assert!(interne.autorise("nouvelOnglet") && interne.autorise("zapChoisi"));
        // Meme avec le jeton, et tout ce qu'une page web peut dire dans un onglet compris.
        let extension = Droits { distant: true, extension: true, signe: true, maj_proposee: true, astuce_affichee: true, ..interne };
        assert!(extension.autorise("ongletActif"));
        for m in ["nouvelOnglet", "naviguer", "reglage", "extCall", "clicPage", "pret", "apercuOuvrir"].into_iter().chain(SIGNES) {
            assert!(!extension.autorise(m), "{m} depuis une extension doit etre refuse");
        }
        let site = Droits { extension: false, ..extension };
        assert!(!site.autorise("ongletActif") && !site.autorise("nouvelOnglet"));
    }

    #[test]
    fn un_manifeste_localise_livre_son_nom_et_sa_description() {
        // Un manifeste d'extension localisee ne contient que des jetons `__MSG_…__`.
        let racine = std::env::temp_dir().join(format!("trame-localisation-{}", std::process::id()));
        let locales = racine.join("_locales").join("fr");
        std::fs::create_dir_all(&locales).unwrap();
        std::fs::write(
            locales.join("messages.json"),
            r#"{"appName":{"message":"Bitwarden"},"EXTDESC":{"message":"Gestionnaire de mots de passe"}}"#,
        )
        .unwrap();
        let manifeste: Value = serde_json::from_str(
            r#"{"name":"__MSG_appName__","description":"__MSG_extDesc__","default_locale":"fr"}"#,
        )
        .unwrap();
        assert_eq!(extensions_chrome::nom_extension_chrome(&manifeste, &racine), "Bitwarden");
        // La cle de `messages.json` est insensible a la casse, comme dans Chromium.
        assert_eq!(
            extensions_chrome::localiser_champ(&manifeste, &racine, "description").as_deref(),
            Some("Gestionnaire de mots de passe")
        );
        let _ = std::fs::remove_dir_all(&racine);
    }
}
