//! Coeur de Trame : l'etat, les surfaces, les commandes.
//!
//! Trois surfaces d'interface (chacune sa webview enfant) :
//!   - `rail`  : le rail des fils et des onglets, pleine hauteur, a gauche ;
//!   - `barre` : la Couture et les commandes, en haut a droite ;
//!   - `vue`   : la trame tissee, creee a la demande, dans la zone de contenu.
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
    /// Les pages quittees, a cacher pour de bon une fois la nouvelle affichee (voir montrer_seul).
    CacherDiffere(Vec<TabId>),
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
    /// Trame est-il le navigateur par defaut de Windows ? (lu en arriere-plan)
    ParDefaut(bool),
    /// L'apercu a navigue (lien suivi dedans) : son adresse courante.
    ApercuAdresse(String),
    /// Reponse du moteur a une demande de mise en pause d'un onglet cache.
    PauseOnglet { onglet: TabId, faite: bool },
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
    fenetre_basculee: bool,
    profil: Profil,
    proxy: EventLoopProxy<UserEvent>,

    session: Session,
    actif: Option<TabId>,
    rail_replie: bool,
    vue_trame: bool,
    panneau_ouvert: bool,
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
    /// Couleur annoncee par la page visible (`<meta name="theme-color">`), en mode dynamique.
    teinte_site: Option<String>,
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
    defaire_site: Option<(u64, Vec<Fil>, Vec<(TabId, ThreadId)>)>,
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
    /// Nettoyage des adresses : (actif, garder l'affiliation), partage avec les gardes de
    /// navigation (qui vivent dans les webviews, hors de la boucle).
    nettoyage: std::sync::Arc<(std::sync::atomic::AtomicBool, std::sync::atomic::AtomicBool)>,
    /// Portier « tunnel obligatoire » : `true` quand le reglage est allume ET qu'aucun tunnel n'est
    /// monte. Partage avec les gardes de navigation, qui refusent alors tout site.
    tunnel_bloque: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Le tunnel monte, s'il y en a un (sa description), et l'instant de la derniere verification.
    tunnel: Option<String>,
    tunnel_verifie: u64,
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

mod aide;
mod ajuster;
mod depannage;
mod nouveautes;
mod rangement;
mod rangement_existant;
mod fenetre;
mod flottant;
mod outils;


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
            fenetre_basculee: false,
            profil,
            proxy,
            session: Session::default(),
            actif: None,
            rail_replie: false,
            vue_trame: false,
            panneau_ouvert: false,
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
            teinte_site: None,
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
            tunnel: None,
            tunnel_verifie: 0,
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
        app.creer_surfaces();
        // Les onglets ne sont ouverts qu'une fois le moteur d'extensions interroge (voir
        // `UserEvent::MoteurListe`) : les extensions qui lui manquent sont ajoutees AVANT la
        // premiere page, et celles qu'il a deja ne sont pas reinstallees. Filet : 3 s au plus.
        app.moteur_interroge = true;
        app.interroger_moteur();
        app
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

    // ---------------------------------------------------------------- demarrage

    fn charger_donnees(&mut self) {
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

    fn creer_surfaces(&mut self) {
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
    fn demarrer_tunnel_integre(&mut self) {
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
    fn habiller<'a>(&mut self, builder: WebViewBuilder<'a>) -> WebViewBuilder<'a> {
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
        builder.with_additional_browser_args(&avec_acceleration(arguments, acceleration))
    }

    /// Au demarrage, une fois la liste du moteur connue : ajoute les extensions du dossier que
    /// le moteur n'a pas (premiere installation, dossier depose a la main). En silence : ni
    /// message, ni rechargement de page.
    fn aligner_extensions_au_demarrage(&mut self, chargees: &[crate::moteur_ext::Chargee]) {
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
    fn reinstaller_apres_restauration(&mut self) {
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
    fn garde_navigation(&self, origine: Option<TabId>) -> impl Fn(String) -> bool + 'static {
        let proxy = self.proxy.clone();
        let tunnel = self.tunnel_bloque.clone();
        move |url: String| {
            if urls::interne_chromium(&url) {
                let _ = proxy.send_event(UserEvent::NavigationRefusee(url));
                return false;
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
    fn appliquer_anti_pistage(&self, webview: Option<&WebView>) {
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
    fn appliquer_nettoyage(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        self.nettoyage.0.store(self.reglages.nettoyer_adresses, Relaxed);
        self.nettoyage.1.store(self.reglages.garder_affiliation, Relaxed);
    }

    /// Relit l'état du réseau et met à jour le portier « tunnel obligatoire ».
    ///
    /// Au plus une lecture toutes les 5 s (une enumeration de cartes n'est pas gratuite et rien ne
    /// change a cette echelle), sauf `force` : au demarrage, quand le reglage bouge, et quand on
    /// demande « Réessayer ».
    fn verifier_tunnel(&mut self, force: bool) {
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
    fn reprendre_pages_bloquees(&mut self) {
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
    fn tunnel_bloque(&self, url: &str) -> bool {
        self.reglages.tunnel_oblige && self.tunnel.is_none() && !urls::interne_ou_locale(url)
    }

    /// L'adresse de la page qui explique le portier, avec l'adresse visée en paramètre : le bouton
    /// « Réessayer » la reprend pour ouvrir la page quand le tunnel est monté.
    fn page_tunnel(&self, cible: &str) -> String {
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
    fn palette(&self) -> crate::teinte::Palette {
        crate::teinte::palette(&self.reglages.theme, self.teinte_site.as_deref())
    }

    /// Le fond d'une webview avant qu'elle ne peigne : celui de la teinte, pas un bleu fixe.
    fn couleur_fond(&self) -> (u8, u8, u8, u8) {
        crate::teinte::couleur_fond(&self.palette())
    }

    fn creer_surface(&mut self, nom: &str, source: Source) -> Option<WebView> {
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
            .with_initialization_script(&crate::jeton::poser(RACCOURCIS))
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
                Some(w)
            }
            Err(e) => {
                alerte!("surface {nom} : creation impossible ({e})");
                None
            }
        }
    }

    fn creer_vue_trame(&mut self) -> Option<WebView> {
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

    fn creer_onglet_webview(&mut self, id: TabId) -> Option<WebView> {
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
            .with_initialization_script_for_main_only(&crate::teinte::injecter(INCRUSTATION, &palette_onglet), false)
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

    fn restaurer_maintenant(&mut self) {
        self.restaure = true;
        self.restaurer();
        self.pousser_etat();
    }

    fn restaurer(&mut self) {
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

    // ---------------------------------------------------------------- geometrie

    pub fn geometrie_courante(&self) -> Geometrie {
        let taille = self.window.inner_size();
        // Style « bandeau » : la barre commence par la bande de la fenetre (28 px).
        let base = self.hauteur_titre()
            + if self.reglages.barre_extensions {
                shell::BARRE_H + shell::EXT_H
            } else {
                shell::BARRE_H
            };
        let barre = if self.panneau_ouvert { self.panneau_hauteur.max(base) } else { base };
        let echelle = self.window.scale_factor();
        let mut geo = shell::geometrie(
            taille.width,
            taille.height,
            echelle,
            self.rail_replie,
            barre,
            base,
            if self.zap_ouvert { shell::ZAP_LARGEUR } else { 0.0 },
        );
        // Menu en colonne (page, extensions, commandes) : la region ne decoupe que la colonne,
        // la page reste visible autour. Le plafond de 72 % (fait pour la Couture, pleine
        // largeur) coupait le bas du menu d'un onglet sans qu'on puisse le faire defiler
        // (retour de Clement, 2026-11-22) : ici, la barre peut aller jusqu'au bas de la fenetre.
        if self.panneau_ouvert && self.panneau_zone.is_some() {
            let voulu = (barre * echelle).round();
            let (_, _, _, h_barre) = rect_physique(geo.barre);
            if voulu > h_barre as f64 {
                let (bx, by, bl, _) = rect_physique(geo.barre);
                let h = (voulu as i32).min(taille.height as i32);
                geo.barre = wry::Rect {
                    position: tao::dpi::PhysicalPosition::new(bx, by).into(),
                    size: tao::dpi::PhysicalSize::new(bl.max(1) as u32, h.max(1) as u32).into(),
                };
            }
        }
        // Fenetre d'extension : a la taille de son contenu, accrochee sous la barre a droite
        // (Chrome l'accroche sous le bouton ; ici le bouton est a droite lui aussi).
        if let (true, Some(_), Some((l, h))) =
            (self.zap_ouvert, self.panneau_extension.as_ref(), self.popup_taille)
        {
            let (cx, cy, cl, ch) = rect_physique(geo.contenu);
            let marge = (8.0 * echelle).round() as i32;
            let l = ((l * echelle).round() as i32).clamp(1, (cl - 2 * marge).max(1));
            let h = ((h * echelle).round() as i32).clamp(1, (ch - marge).max(1));
            let x = (cx + cl - l - marge).max(cx);
            geo.zap = wry::Rect {
                position: tao::dpi::PhysicalPosition::new(x, cy).into(),
                size: tao::dpi::PhysicalSize::new(l as u32, h as u32).into(),
            };
        }
        // Choix d'un élément, volet ouvert : la page s'arrête au bord du volet, au lieu de passer
        // dessous (le volet se pose d'habitude PAR-DESSUS, pour ne pas faire bouger la page).
        if self.zap_ouvert && self.panneau_extension.is_none() && self.choix_zap.is_some() && self.choix_zap == self.actif {
            let (cx, cy, cl, ch) = rect_physique(geo.contenu);
            let (zx, _, _, _) = rect_physique(geo.zap);
            let l = (zx - cx).clamp(1, cl.max(1));
            geo.contenu = wry::Rect {
                position: tao::dpi::PhysicalPosition::new(cx, cy).into(),
                size: tao::dpi::PhysicalSize::new(l as u32, ch.max(1) as u32).into(),
            };
        }
        geo
    }

    /// Une video demande (ou quitte) le plein ecran.
    fn sur_plein_ecran(&mut self, onglet: TabId, actif: bool) {
        if actif {
            let mode = self.reglages.plein_ecran.clone();
            // Sortie de plein écran en cours : un « plein écran » signalé maintenant est le refLET
            // de l'état d'avant (voir `plein_ecran_quitte`). Ne pas y rentrer.
            if let Some((quitte, quand)) = self.plein_ecran_quitte {
                if quitte == onglet && maintenant_ms().saturating_sub(quand) < 1_500 {
                    info!("onglet {onglet} : plein ecran ignore (on vient d'en sortir)");
                    return;
                }
            }
            if mode == "page" || Some(onglet) != self.actif || self.plein_ecran.is_some() {
                return;
            }
            self.plein_ecran = Some(onglet);
            self.fenetre_basculee = mode == "ecran" && self.window.fullscreen().is_none();
            if self.fenetre_basculee {
                self.window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
            }
            info!("onglet {onglet} : plein ecran ({mode})");
        } else {
            if self.plein_ecran != Some(onglet) {
                return;
            }
            self.quitter_plein_ecran();
        }
        self.appliquer_geometrie();
    }

    /// Rend l'interface (fin du plein ecran, ou l'onglet n'est plus celui affiche).
    fn quitter_plein_ecran(&mut self) {
        let Some(id) = self.plein_ecran.take() else { return };
        self.plein_ecran_quitte = Some((id, maintenant_ms()));
        // Le moteur garde SON état de plein écran (`ContainsFullScreenElement`). Sortir du plein
        // écran sans le lui dire laissait la page en affichage plein écran dans une fenêtre
        // normale : vidéo « beuguée », et fenêtre qui saute en réessayant d'y retourner (constat
        // de Clément, 2026-11-27). On lui demande donc de sortir : les deux états restent égaux.
        self.eval_sur(
            Source::Onglet(id),
            "document.fullscreenElement && document.exitFullscreen && document.exitFullscreen();",
        );
        if std::mem::take(&mut self.fenetre_basculee) {
            self.window.set_fullscreen(None);
        }
        for w in self.rail.iter().chain(self.barre.iter()) {
            let _ = w.set_visible(true);
        }
    }

    pub fn appliquer_geometrie(&mut self) {
        // Plein ecran d'une video : l'onglet couvre toute la fenetre, le reste est cache.
        if let Some(id) = self.plein_ecran {
            if Some(id) != self.actif || !self.webviews.contains_key(&id) {
                self.quitter_plein_ecran();
            } else {
                let taille = self.window.inner_size();
                let tout = wry::Rect {
                    position: tao::dpi::PhysicalPosition::new(0, 0).into(),
                    size: tao::dpi::PhysicalSize::new(taille.width.max(1), taille.height.max(1)).into(),
                };
                for w in self.rail.iter().chain(self.barre.iter()).chain(self.zap.iter()).chain(self.vue.iter()) {
                    let _ = w.set_visible(false);
                }
                for (autre, w) in self.webviews.iter() {
                    if *autre == id {
                        let _ = w.set_bounds(tout);
                        let _ = w.set_visible(true);
                        crate::fenetres::au_premier_plan(w);
                    } else {
                        let _ = w.set_visible(false);
                    }
                }
                return;
            }
        }
        let geo = self.geometrie_courante();
        if let Some(w) = &self.rail {
            let _ = w.set_bounds(geo.rail);
        }
        if let Some(w) = &self.barre {
            let _ = w.set_bounds(geo.barre);
        }
        if let Some(w) = &self.vue {
            let _ = w.set_bounds(geo.contenu);
        }
        if let Some(w) = &self.zap {
            let _ = w.set_bounds(geo.zap);
            let _ = w.set_visible(self.zap_ouvert);
        }
        let actif = self.actif;
        let vue = self.vue_trame;
        let cote = self.rects_cote(&geo);
        for (id, w) in self.webviews.iter() {
            match cote {
                Some((g, d, gauche, droite, _)) if *id == g || *id == d => {
                    let _ = w.set_bounds(if *id == g { gauche } else { droite });
                    crate::moteur_ext::regler_visible(w, true);
                }
                _ => {
                    let _ = w.set_bounds(geo.contenu);
                    crate::moteur_ext::regler_visible(w, Some(*id) == actif && !vue);
                }
            }
        }
        self.superposer(&geo);
    }

    /// Le menu des extensions, la Couture et la fenetre d'extension se posent PAR-DESSUS la
    /// page : toutes les webviews se clippent entre soeurs, le panneau de droite puis la barre
    /// passent au premier plan, et la barre agrandie est decoupee a la ligne du haut plus la
    /// colonne du menu (coins arrondis). Voir `fenetres.rs`.
    fn superposer(&self, geo: &Geometrie) {
        let toutes = self
            .webviews
            .values()
            .chain(self.vue.iter())
            .chain(self.zap.iter())
            .chain(self.barre.iter())
            .chain(self.rail.iter());
        for w in toutes {
            crate::fenetres::clip_soeurs(w);
        }
        let echelle = self.window.scale_factor();
        let reduite = self.window.is_minimized();
        // Coup d'oeil : au-dessus de la page, sous la fenetre d'extension et la barre ; coins
        // arrondis (region) et ombre.
        match (&self.apercu, &self.ombre_apercu) {
            (Some(w), ombre) if !reduite => {
                let (cx, cy, cl, ch) = rect_physique(geo.contenu);
                let (l, h) = (((cl as f64) * 0.84) as i32, ((ch as f64) * 0.88) as i32);
                let (x, y) = (cx + (cl - l) / 2, cy + (ch - h) / 2);
                let _ = w.set_bounds(wry::Rect {
                    position: tao::dpi::PhysicalPosition::new(x, y).into(),
                    size: tao::dpi::PhysicalSize::new(l.max(1) as u32, h.max(1) as u32).into(),
                });
                crate::fenetres::clip_soeurs(w);
                crate::fenetres::au_premier_plan(w);
                let rayon = (14.0 * echelle).round() as i32;
                crate::fenetres::region(w, Some((&[], &[(0, 0, l, h)], rayon)));
                if let Some(o) = ombre {
                    o.montrer(crate::ombre::Forme { x, y, largeur: l, hauteur: h, rayon }, echelle);
                }
            }
            (_, Some(o)) => o.cacher(),
            _ => {}
        }
        if self.zap_ouvert {
            if let Some(w) = &self.zap {
                crate::fenetres::au_premier_plan(w);
            }
        }
        // Ombre de la fenetre d'extension (pas du panneau du zappeur, colle au bord).
        if let Some(o) = &self.ombre_popup {
            if self.zap_ouvert && self.panneau_extension.is_some() && !reduite {
                let (x, y, l, h) = rect_physique(geo.zap);
                o.montrer(crate::ombre::Forme { x, y, largeur: l, hauteur: h, rayon: 0 }, echelle);
            } else {
                o.cacher();
            }
        }
        let Some(barre) = &self.barre else { return };
        crate::fenetres::au_premier_plan(barre);
        if !self.panneau_ouvert || reduite {
            crate::fenetres::region(barre, None);
            if let Some(o) = &self.ombre_menu {
                o.cacher();
            }
            return;
        }
        let (bx, by, bl, bh) = rect_physique(geo.barre);
        let (_, cy, _, _) = rect_physique(geo.contenu);
        let base = (cy - by).max(1);
        let ligne = [(0, 0, bl, base)];
        let dessous = (bh - base).max(1);
        match self.panneau_zone {
            Some((x, l, haut)) => {
                // Meme precaution que dans `shell::geometrie` : sur une fenetre minuscule, les
                // bornes hautes de ces `clamp` tombent sous leurs bornes basses (mesure du
                // 2026-11-22, fenetre reduite).
                let x = ((x * echelle).round() as i32).clamp(0, (bl - 1).max(0));
                let l = ((l * echelle).round() as i32).clamp(1, (bl - x).max(1));
                let rayon = (12.0 * echelle).round() as i32;
                let haut = (haut * echelle).round() as i32;
                // Menu pose plus bas (clic droit sur un onglet) : une carte detachee, quatre
                // coins arrondis. Sinon la colonne remonte sous la ligne du haut pour que ses
                // coins hauts arrondis n'y creusent pas d'encoche : seuls les bas se voient.
                let (colonne, ombre_y) = if haut > base && haut < bh - 1 {
                    ((x, haut, l, bh - haut), haut)
                } else {
                    ((x, base - rayon, l, dessous + rayon), base)
                };
                crate::fenetres::region(barre, Some((&ligne, &[colonne], rayon)));
                if let Some(o) = &self.ombre_menu {
                    o.montrer(
                        crate::ombre::Forme { x: bx + x, y: by + ombre_y, largeur: l, hauteur: bh - ombre_y, rayon },
                        echelle,
                    );
                }
            }
            None => {
                let tout = [(0, base, bl, dessous)];
                crate::fenetres::region(barre, Some((&ligne, &tout, 0)));
                if let Some(o) = &self.ombre_menu {
                    o.montrer(
                        crate::ombre::Forme { x: bx, y: by + base, largeur: bl, hauteur: dessous, rayon: 0 },
                        echelle,
                    );
                }
            }
        }
        let _ = bx;
    }

    /// La fenetre a bouge : les ombres (fenetres a part) la suivent.
    pub fn deplacee(&mut self) {
        let geo = self.geometrie_courante();
        self.superposer(&geo);
    }

    pub fn redimensionner(&mut self) {
        // Fenetre reduite dans la barre des taches : Windows ne lui laisse qu'une taille
        // symbolique. Rien a disposer tant qu'elle est la, et sa geometrie ne veut plus rien
        // dire ; la restauration renvoie un `Resized` avec la vraie taille.
        if self.window.is_minimized() {
            return;
        }
        let taille = self.window.inner_size();
        self.derniere_taille = (taille.width, taille.height);
        self.appliquer_geometrie();
        self.suivre_agrandissement();
        self.pousser_etat();
    }

    /// La fenetre vient de reprendre le focus (alt-tab, clic sur la barre de titre) : on le
    /// redonne a la webview active, sinon les raccourcis clavier ne partent plus vers la page
    /// tant que l'utilisateur n'a pas reclique dedans.
    pub fn refocaliser(&mut self) {
        // De retour des Parametres de Windows ? L'etat « navigateur par defaut » a pu changer.
        if self.par_defaut.is_some() {
            self.verifier_par_defaut();
        }
        if self.vue_trame {
            if let Some(vue) = &self.vue {
                let _ = vue.focus();
            }
            return;
        }
        if let Some(id) = self.actif {
            if let Some(w) = self.webviews.get(&id) {
                let _ = w.focus();
            }
        }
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
    fn adresse_propre(&self, url: String) -> String {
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

    fn naviguer_actif(&mut self, saisie: &str) {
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
    fn naviguer_dedans(&mut self, id: TabId, url: String) {
        if self.trouver(id).is_none() {
            return;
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
    fn montrer_seul(&mut self, id: TabId, montrer: bool) {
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
    fn cacher_differe(&mut self, ids: Vec<TabId>) {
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
    fn activer(&mut self, id: TabId) {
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
    fn relever_liens_externes(&mut self) {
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
    fn verifier_par_defaut(&self) {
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
    fn secours_chargement(&mut self, now: u64) {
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
    fn ouvrir_apercu(&mut self, url: &str) {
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
            .with_initialization_script(&crate::teinte::injecter(APERCU, &palette_apercu))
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

    fn fermer_apercu(&mut self) {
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
    fn ajuster_memoire(&mut self, now: u64) {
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

    fn reveiller(&mut self, id: TabId) {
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

    fn endormir(&mut self, id: TabId) -> bool {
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

    fn fermer_onglet(&mut self, id: TabId) {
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

    fn rouvrir_ferme(&mut self) {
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

    fn nettoyer_fils(&mut self) {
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

    fn renommer_fils_auto(&mut self) {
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

    fn deplacer_vers_fil(&mut self, onglet: TabId, fil: ThreadId) {
        if self.onglet_mut(onglet).is_none() {
            return;
        }
        // Fil 0 = la zone « Deposer ici pour ouvrir un nouveau fil » : on le cree ici.
        // Sans ce cas, le depot etait ignore (aucun fil ne porte l'id 0).
        let fil = if fil == 0 {
            let id_fil = self.prochain_id_fil();
            self.session.fils.push(Fil::neuf(id_fil, format!("Fil {id_fil}"), maintenant_ms()));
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
    fn rejoindre_fil_du_site(&mut self, id: TabId) {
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
    fn ranger_par_site(&mut self, choix: Vec<Vec<ThreadId>>) -> usize {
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
    fn defaire_ranger_par_site(&mut self) -> bool {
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

    fn fusionner_fils(&mut self, a: ThreadId, b: ThreadId) {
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

    fn sceller_fil(&mut self, fil: ThreadId) {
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

    fn ouvrir_capsule(&mut self, chemin: &str) {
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

    // ---------------------------------------------------------------- battement

    pub fn tick(&mut self) {
        let now = maintenant_ms();
        let dt = now.saturating_sub(self.dernier_tick).max(1) as f64;
        self.dernier_tick = now;

        let actif = self.actif;
        let mut endormir: Vec<TabId> = Vec::new();
        if self.reglages.veille_auto {
            for o in self.session.onglets.iter_mut() {
                vitality::decroitre(o, dt, now);
                if Some(o.id) != actif && o.eveille && vitality::doit_dormir(o) {
                    endormir.push(o.id);
                }
            }
        } else {
            for o in self.session.onglets.iter_mut() {
                vitality::decroitre(o, dt, now);
            }
        }

        // Budget : on ne garde pas plus de `budget` webviews vivantes.
        let budget = self.budget_courant();
        let mut vivantes = self.webviews.len();
        if vivantes > budget {
            let mut candidats: Vec<(TabId, f32)> = self
                .webviews
                .keys()
                .copied()
                .filter(|id| Some(*id) != actif && !endormir.contains(id) && !self.incrustes.contains(id))
                // Un épinglé (Gmail, une messagerie) doit rester vivant pour recevoir.
                .filter(|id| !self.trouver(*id).map(|o| o.epingle).unwrap_or(false))
                .map(|id| (id, self.trouver(id).map(|o| o.vitalite).unwrap_or(0.0)))
                .collect();
            candidats.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal));
            for (id, _) in candidats {
                if vivantes <= budget {
                    break;
                }
                endormir.push(id);
                vivantes -= 1;
            }
        }

        let mut effectivement = 0usize;
        for id in endormir {
            if self.endormir(id) {
                effectivement += 1;
            }
        }
        if effectivement > 0 {
            if now.saturating_sub(self.dernier_toast) > 20_000 {
                self.dernier_toast = now;
                self.signaler(&format!(
                    "{effectivement} onglet(s) en veille — un clic les reveille, rien n'est ferme."
                ));
            }
            self.marquer_modifie();
            self.pousser_etat();
        }

        self.ajuster_memoire(now);
        self.secours_chargement(now);
        self.relever_liens_externes();
        self.outils_tick(now);
        self.aide_tick();
        self.depannage_tick(now);
        self.sauvegarde_auto_tick(now);
        // Une seule tentative de plus sur les profils prives, quelques secondes apres le
        // demarrage : Chromium peut avoir recree le dossier de celui qu'il connaissait. Insister
        // davantage ne converge pas (il le recree a chaque effacement) — le demarrage suivant
        // reprend le travail, et c'est sans consequence : le dossier recree est vide.
        if self.purge_prives_prochain != 0 && now >= self.purge_prives_prochain {
            self.purge_prives_prochain = 0;
            let dossier = self.profil.dossier_webview2();
            purger_profils_prives(&dossier);
        }
        // 8 s au lieu de 3 : chaque sauvegarde fait un `fsync` (ecriture atomique), et pendant
        // une lecture on marque l'etat modifie a chaque defilement — soit un fsync toutes les
        // 3 s pour une position de lecture. La session est de toute facon sauvegardee a la
        // fermeture ; le pire cas d'un plantage est de perdre 8 s de position, pas des onglets.
        if self.modifie && now.saturating_sub(self.derniere_sauvegarde) > 8_000 {
            self.sauver();
        }

        // Garde-fou de taille : si un evenement de redimensionnement s'est perdu (fenetre
        // deplacee entre deux ecrans, maximisation, changement de DPI), les webviews
        // garderaient l'ancienne taille et la page serait rognee. On compare, on reapplique.
        // Jamais quand la fenêtre est réduite : sa taille symbolique (144x19) ne correspond
        // jamais, `redimensionner` l'ignore, et la ligne revenait chaque seconde — 153 000
        // lignes dans le journal de Clément au 2026-12-11.
        let taille = self.window.inner_size();
        if !self.window.is_minimized()
            && (taille.width != self.derniere_taille.0 || taille.height != self.derniere_taille.1)
        {
            info!(
                "taille de fenetre : {:?} -> {}x{}",
                self.derniere_taille, taille.width, taille.height
            );
            self.redimensionner();
        }

        if !self.epingles_reveilles && now.saturating_sub(self.demarrage_ms) > 5_000 {
            self.epingles_reveilles = true;
            let dormants: Vec<TabId> = self
                .session
                .onglets
                .iter()
                .filter(|o| o.epingle && Some(o.id) != self.actif && !self.webviews.contains_key(&o.id))
                .map(|o| o.id)
                .collect();
            for id in dormants {
                info!("onglet {id} : épinglé, réveillé au démarrage");
                self.reveiller(id);
            }
            if let Some(id) = self.actif {
                self.montrer_seul(id, !self.vue_trame);
            }
        }

        // Verification unique que l'interface a bien demarre.
        if !self.surfaces_verifiees && now.saturating_sub(self.demarrage_ms) > 3_000 {
            self.surfaces_verifiees = true;
            self.verifier_surfaces();
        }
    }

    pub fn memoire(&mut self, mut mesure: probe::Mesure) {
        // Sonde `TRAME_MEMOIRE_LIBRE=<Mo>` (diagnostic) : simule un PC a court de memoire, pour
        // eprouver le budget adapte sans saturer la machine de test.
        if let Some(simulee) = std::env::var("TRAME_MEMOIRE_LIBRE")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
        {
            mesure.dispo_mo = simulee;
        }
        let variation = (mesure.mo - self.memoire_mo).abs();
        let variation_ext = (mesure.extensions_mo - self.derniere_mesure.extensions_mo).abs();
        self.memoire_mo = mesure.mo;
        self.memoire_processus = mesure.processus;
        self.derniere_mesure = mesure;

        // Budget adapte a la memoire libre : calcule ICI, a la mesure, et pas a chaque battement
        // (sinon une memoire libre perimee ferait endormir des onglets en rafale).
        if self.reglages.budget_auto {
            let plafond = self.reglages.budget_borne();
            let permis = budget_adapte(plafond, self.webviews.len(), mesure.dispo_mo);
            if Some(permis) != self.budget_memoire {
                if permis < plafond {
                    info!(
                        "memoire libre {:.0} Mo : {permis} onglet(s) ouvert(s) au plus (plafond {plafond})",
                        mesure.dispo_mo
                    );
                } else if self.budget_memoire.map(|b| b < plafond).unwrap_or(false) {
                    info!("memoire libre {:.0} Mo : retour au plafond ({plafond})", mesure.dispo_mo);
                }
                self.budget_memoire = Some(permis);
            }
        } else {
            self.budget_memoire = None;
        }

        // Cout d'une extension, par difference, 12 s apres son allumage ou son extinction.
        if let Some((id, avant, t0, allumage)) = self.mesure_extension.clone() {
            if maintenant_ms().saturating_sub(t0) >= 12_000 {
                self.mesure_extension = None;
                let ecart = if allumage {
                    mesure.extensions_mo - avant
                } else {
                    avant - mesure.extensions_mo
                };
                if ecart >= 1.0 {
                    info!(
                        "extension {id} : {:.0} Mo mesures ({})",
                        ecart,
                        if allumage { "a l'allumage" } else { "liberes a l'extinction" }
                    );
                    self.reglages.extensions_cout.insert(
                        id,
                        CoutExtension {
                            mo: (ecart * 10.0).round() / 10.0,
                            quand: maintenant_ms(),
                        },
                    );
                    self.profil.sauver_reglages(&self.reglages);
                    self.pousser_etat();
                } else {
                    info!("extension {id} : ecart de memoire non significatif ({ecart:.1} Mo), rien n'est note");
                }
            }
        }

        if variation > 8.0 || variation_ext > 4.0 {
            self.pousser_budget();
        }
    }

    /// Nombre d'onglets ouverts permis maintenant : le plafond choisi, abaisse par la memoire
    /// libre quand le reglage automatique est actif.
    fn budget_courant(&self) -> usize {
        let plafond = self.reglages.budget_borne();
        match (self.reglages.budget_auto, self.budget_memoire) {
            (true, Some(permis)) => permis.min(plafond),
            _ => plafond,
        }
    }

    fn marquer_modifie(&mut self) {
        self.modifie = true;
    }

    pub fn sauver(&mut self) {
        // Les adresses changees sans rechargement (YouTube) : sinon la session rouvrirait
        // l'accueil du site au lieu de la video.
        let vivants: Vec<TabId> = self.webviews.keys().copied().collect();
        for id in vivants {
            self.actualiser_adresse(id);
        }
        self.session.rail_replie = self.rail_replie;
        self.session.actif = self.actif;
        // On ne touche JAMAIS a l'etat d'execution en memoire : la copie persistee n'a pas
        // a connaitre les webviews vivantes, mais l'application, elle, en a besoin.
        // Les fils prives sont retires ici, et nulle part ailleurs : ce qui n'est pas ecrit ne
        // peut pas etre relu au demarrage suivant.
        let mut session = crate::model::session_sans_prives(&self.session);
        for o in session.onglets.iter_mut() {
            o.eveille = false;
            o.chargement = false;
        }
        self.profil.sauver_session(&session);
        self.profil.sauver_ext_storage(&self.ext_storage);
        self.derniere_sauvegarde = maintenant_ms();
        self.modifie = false;
    }

    // ---------------------------------------------------------------- etat vers l'interface

    fn instantane(&self) -> Value {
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
            "version": crate::maj::ACTUELLE,
            "theme": self.reglages.theme,
            "railStyle": { "acces": self.reglages.rail_acces(), "onglets": self.reglages.rail_onglets() },
            // La teinte du site n'est poussee qu'en mode dynamique : ailleurs elle ne sert a rien.
            "teinteSite": if self.reglages.theme == "dynamique" { self.teinte_site.clone() } else { None },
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
                "accelerationMaterielle": self.reglages.acceleration_materielle,
                "accelerationEnCours": self.acceleration_moteur.unwrap_or(self.reglages.acceleration_materielle),
                "rangement": self.etat_rangement(),
                "lectureExclus": self.reglages.lecture_exclus.clone(),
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
    fn pousser_etat(&mut self) {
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
    fn envoyer_etat(&mut self) {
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
        if let Some(w) = &self.zap {
            let _ = w.evaluate_script(&js);
        }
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
    fn budget_json(&self) -> Value {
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

    fn pousser_budget(&mut self) {
        let budget = self.budget_json();
        let js = format!("window.trame && window.trame.budget({budget})");
        for w in [
            self.rail.as_ref(),
            self.barre.as_ref(),
            self.vue.as_ref(),
            self.zap.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = w.evaluate_script(&js);
        }
    }

    fn signaler(&mut self, message: &str) {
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
    fn signaler_avec_action(&mut self, texte: &str, libelle: &str, message: &str) {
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

    fn eval_sur(&self, source: Source, js: &str) {
        let cible = match source {
            Source::Rail => self.rail.as_ref(),
            Source::Barre => self.barre.as_ref(),
            Source::Vue => self.vue.as_ref(),
            Source::Zap => self.zap.as_ref(),
            Source::Apercu => self.apercu.as_ref(),
            Source::Onglet(id) => self.webviews.get(&id),
        };
        if let Some(w) = cible {
            if let Err(e) = w.evaluate_script(js) {
                alerte!("evaluate_script a echoue : {e}");
            }
        }
    }

    // ---------------------------------------------------------------- evenements

    pub fn traiter(&mut self, evenement: UserEvent) {
        match evenement {
            UserEvent::Ipc { source, corps, origine } => self.traiter_ipc(source, &corps, &origine),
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
                        self.pousser_etat();
                    }
                }
                self.capturer_icone_si_utile(onglet);
            }
            UserEvent::IconeImage { onglet, donnees } => self.icone_capturee(onglet, donnees),
            UserEvent::CookiesEffaces { onglet, site, nombre, erreur } => self.cookies_effaces(onglet, &site, nombre, erreur),
            UserEvent::ZapApercu { cle, octets } => self.zap_apercu_recu(cle, octets),
            UserEvent::PleinEcran { onglet, actif } => self.sur_plein_ecran(onglet, actif),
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
                            self.surgissante_bloquee = Some((onglet, url));
                            self.signaler_avec_action(
                                &format!("Fenêtre surgissante bloquée : {domaine}"),
                                "Ouvrir à côté",
                                "surgissanteOuvrir",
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
            UserEvent::Log(ligne) => info!("{ligne}"),
            UserEvent::CacherDiffere(ids) => self.cacher_differe(ids),
            UserEvent::Installation { libelle, issue } => self.fin_installation(libelle, issue),
            UserEvent::Sauvegarde(issue) => self.fin_sauvegarde(issue),
            UserEvent::MajTelechargee { chemin, version } => self.maj_telechargee(chemin, version),
            UserEvent::TaillePopup { largeur, hauteur } => {
                // Bornes d'une fenetre d'action de Chrome : 25 a 800 px de large, 25 a 600 de haut.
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

    fn sur_chargement(&mut self, id: TabId, termine: bool, url: String) {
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
fn etat_tunnels(racine: &std::path::Path) -> serde_json::Value {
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

    fn traiter_ipc(&mut self, source: Source, corps: &str, origine: &str) {
        let Ok(v) = serde_json::from_str::<Value>(corps) else {
            return;
        };
        let Some(m) = v["m"].as_str() else { return };

        let distant = matches!(source, Source::Onglet(_) | Source::Apercu) && !self.source_interne(source, origine);
        let droits = Droits {
            apercu: matches!(source, Source::Apercu),
            distant,
            signe: crate::jeton::valide(v["jeton"].as_str()),
            maj_proposee: self.maj.is_some(),
            astuce_affichee: self.aide.proposee.is_some(),
        };
        if !droits.autorise(m) {
            if distant && SIGNES.contains(&m) {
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
        if self.panneau_ouvert
            && !matches!(source, Source::Barre)
            && !matches!(m, "bulle" | "menuPage" | "menuAcces")
        {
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
                    fenetre.max(720.0)
                } else {
                    720.0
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
                        extensions_chrome::noter_source(&self.profil.racine().to_path_buf(), &id, "import");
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
            "couleur" => {
                let brute = v["valeur"].as_str().unwrap_or("").trim().to_string();
                if couleur_valide(&brute) && self.teinte_site.as_deref() != Some(brute.as_str()) {
                    self.teinte_site = Some(brute);
                    if self.reglages.theme == "dynamique" {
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

    /// Verifie que les surfaces ont bien demarre (une seule fois, en journal).
    fn verifier_surfaces(&mut self) {
        let Some(w) = self.rail.as_ref() else { return };
        let js = r#"JSON.stringify({amorce: typeof window.__trame_amorce, ipc: typeof window.ipc, trame: typeof window.trame})"#;
        let proxy = self.proxy.clone();
        let _ = w.evaluate_script_with_callback(js, move |v| {
            let _ = proxy.send_event(UserEvent::Log(format!("interface : {v}")));
        });
    }

    /// Le message vient-il d'une page de Trame ? Pour un onglet, on juge sur l'adresse que
    /// WebView2 donne pour le document emetteur (`origine`) : l'adresse memorisee de l'onglet
    /// suit la navigation avec un temps de retard. Sans origine (jamais vu), repli sur elle.
    fn source_interne(&self, source: Source, origine: &str) -> bool {
        match source {
            Source::Onglet(id) if origine.is_empty() => self.trouver(id).map(|o| o.interne()).unwrap_or(false),
            Source::Onglet(_) => retranscrire_interne(origine).starts_with("trame://localhost/"),
            Source::Apercu => false,
            _ => true,
        }
    }

    fn ouvrir_action(&mut self, action: &Value) {
        match action["type"].as_str().unwrap_or("") {
            "onglet" => {
                if let Some(id) = action["id"].as_u64() {
                    self.activer(id as TabId);
                }
            }
            "fil" => {
                if let Some(fil) = action["id"].as_u64() {
                    let cible = self
                        .session
                        .onglets
                        .iter()
                        .filter(|o| o.fil == fil as ThreadId)
                        .max_by(|a, b| {
                            a.vitalite
                                .partial_cmp(&b.vitalite)
                                .unwrap_or(Ordering::Equal)
                        })
                        .map(|o| o.id);
                    if let Some(id) = cible {
                        self.activer(id);
                    }
                }
            }
            "historique" | "favori" | "lecture" => {
                if let Some(url) = action["url"].as_str() {
                    self.naviguer_actif(url);
                }
            }
            "navigation" => {
                if let Some(url) = action["url"].as_str() {
                    self.naviguer_actif(url);
                }
            }
            // Une fiche de la Notice proposee par la Couture (Entree) ; son bouton « Faire »
            // envoie directement la commande.
            "aide" => {
                let chapitre = action["chapitre"].as_str().unwrap_or("").to_string();
                self.ouvrir_aide(&chapitre);
            }
            "commande" => {
                if let Some(id) = action["id"].as_str() {
                    self.commande(id);
                }
            }
            _ => {}
        }
    }

    /// Pose une extension de départ dans le profil (`extensions::creer_gabarit`), la charge,
    /// ouvre son dossier pour la modifier et la page d'exemple où elle agit.
    fn creer_extension(&mut self) {
        let dossier = self.profil.dossier_extensions();
        match extensions::creer_gabarit(&dossier) {
            Ok(id) => {
                self.extensions = extensions::charger(&dossier);
                self.appliquer_etat_extensions();
                let nom = self
                    .extensions
                    .iter()
                    .find(|e| e.id == id)
                    .map(|e| e.manifeste.name.clone())
                    .unwrap_or_else(|| id.clone());
                // Sonde des bancs : pas d'Explorateur qui vole le focus.
                if std::env::var_os("TRAME_CACHEE").is_none() {
                    let _ = std::process::Command::new("explorer").arg(dossier.join(&id)).spawn();
                }
                self.ouvrir_onglet(extensions::SITE_GABARIT.to_string(), Declencheur::Saisie, None);
                self.signaler(&format!(
                    "« {nom} » créée : son dossier est ouvert, et example.com montre ce qu'elle fait."
                ));
                self.pousser_etat();
            }
            Err(e) => {
                alerte!("creer une extension : {e}");
                self.signaler(&format!("Impossible de créer l'extension : {e}"));
            }
        }
    }

    fn commande(&mut self, id: &str) {
        match id {
            "nouvel-onglet" => {
                // Meme regle que la touche et le « + » : le nouvel onglet rejoint le groupe de
                // l'onglet affiche, il ne fabrique pas un groupe de plus.
                let fil = self.fil_affiche();
                self.ouvrir_onglet_dans(
                    urls::NOUVEL_ONGLET.to_string(),
                    Declencheur::NouvelOnglet,
                    None,
                    fil,
                );
            }
            "fermer-onglet" => {
                if let Some(id) = self.actif {
                    self.fermer_onglet(id);
                }
            }
            "rouvrir" => self.rouvrir_ferme(),
            "prive" => self.ouvrir_prive(),
            "aide" => {
                let chapitre = self.chapitre_contexte();
                self.ouvrir_aide(chapitre);
            }
            "raccourcis" => self.afficher_calque_raccourcis(),
            "couture" => self.raccourci("couture"),
            "filtrer-rail" => self.raccourci("filtrerRail"),
            "favoris" => self.volet_favoris(Some(true)),
            "reparer" => self.reparer_trame(),
            "rapport" => self.rapport_pour_claude(),
            // Cote a cote avec l'onglet regarde juste avant (« Essayer » de la Notice, astuce).
            "cote" => {
                if let Some(actif) = self.actif {
                    self.cote_avec(actif, None);
                }
            }
            "reglages" => self.ouvrir_reglages(),
            "telechargements" => self.ouvrir_page_interne(PAGE_TELECHARGEMENTS),
            "nouveautes" => self.ouvrir_page_interne(PAGE_NOUVEAUTES),
            "zap" => self.basculer_zap(),
            "trame" => self.basculer_trame(),
            "veille" => {
                let ids: Vec<TabId> = self
                    .session
                    .onglets
                    .iter()
                    .filter(|o| o.eveille && Some(o.id) != self.actif)
                    .map(|o| o.id)
                    .collect();
                let mut n = 0;
                for id in ids {
                    if self.endormir(id) {
                        n += 1;
                    }
                }
                self.signaler(&format!("{n} onglet(s) en veille."));
                self.pousser_etat();
            }
            "capsule" => {
                if let Some(fil) = self.actif.and_then(|id| self.trouver(id)).map(|o| o.fil) {
                    self.sceller_fil(fil);
                }
            }
            "capsules" => {
                let dossier = self.profil.dossier_capsules();
                let _ = std::process::Command::new("explorer").arg(&dossier).spawn();
                self.signaler(&format!("Capsules : {}", dossier.display()));
            }
            "extensions" => {
                self.extensions = extensions::charger(&self.profil.dossier_extensions());
                self.appliquer_etat_extensions();
                self.signaler(&format!("{} extension(s).", self.extensions.len()));
                self.pousser_etat();
            }
            // « Créer une extension » (Notice, Réglages → Extensions → Trame).
            "creer-extension" => self.creer_extension(),
            "rail" => {
                self.rail_replie = !self.rail_replie;
                self.appliquer_geometrie();
                self.pousser_etat();
            }
            "devtools" => {
                let _ = self.traiter_json(json!({"m": "devtools"}));
            }
            "anchrer" => {
                let _ = self.traiter_json(json!({"m": "ancrer", "actif": true}));
            }
            "alire" => {
                let _ = self.traiter_json(json!({"m": "alire", "actif": true}));
            }
            "vider-historique" => {
                let _ = self.traiter_json(json!({"m": "historiqueVider"}));
            }
            _ => {}
        }
    }

    /// Rejoue une commande JSON comme si elle venait de l'interface.
    fn traiter_json(&mut self, v: Value) -> Option<()> {
        self.traiter_ipc(Source::Rail, &v.to_string(), "");
        Some(())
    }

    /// Zoom du texte et de la page, par onglet.
    ///
    /// `WebView2::SetZoomFactor` existe et wry l'expose : inutile de bricoler un `zoom` CSS,
    /// qui casserait la mise en page des sites. Le facteur est garde **par onglet** (relire
    /// une page de documentation grossie ne doit pas grossir la banque en ligne).
    fn zoom_pas(&mut self, sens: i32) {
        let Some(id) = self.actif else { return };
        self.zoom_manuel.insert(id, None);
        self.ajustements.remove(&id);
        let actuel = *self.zooms.get(&id).unwrap_or(&1.0);
        let suivant = zoom_suivant(actuel, sens);
        self.appliquer_zoom(id, suivant);
    }

    fn zoom_reinitialiser(&mut self) {
        if let Some(id) = self.actif {
            self.zoom_manuel.insert(id, None);
            self.ajustements.remove(&id);
            self.appliquer_zoom(id, 1.0);
        }
    }

    fn appliquer_zoom(&mut self, id: TabId, facteur: f64) {
        let facteur = zoom_borne(facteur);
        if (facteur - 1.0).abs() < 0.001 {
            self.zooms.remove(&id);
        } else {
            self.zooms.insert(id, facteur);
        }
        if let Some(w) = self.webviews.get(&id) {
            if let Err(e) = w.zoom(facteur) {
                alerte!("zoom impossible : {e}");
                return;
            }
        }
        info!("zoom onglet {id} : {} %", (facteur * 100.0).round());
        self.signaler(&format!("Zoom : {} %", (facteur * 100.0).round()));
    }

    /// Barre de recherche dans la page (Ctrl+F) : injectee dans l'onglet actif.
    ///
    /// Le code vit dans `ui/recherche.js`, embarque a la compilation pour ne pas dependre du
    /// dossier `ui/` au moment du raccourci. Il ne s'installe que sur une vraie page web :
    /// l'injecter dans l'accueil ou dans une popup d'extension n'aurait aucun sens.
    fn chercher_dans_page(&mut self) {
        let Some(id) = self.actif else { return };
        let Some(onglet) = self.trouver(id) else { return };
        if onglet.interne() || onglet.url.starts_with("chrome-extension:") {
            self.signaler("La recherche dans la page s'applique aux pages web.");
            return;
        }
        if self.vue_trame {
            return;
        }
        let recherche = crate::teinte::injecter(RECHERCHE_PAGE, &self.palette());
        let Some(w) = self.webviews.get(&id) else {
            self.signaler("Cet onglet est en veille : un clic le réveille d'abord.");
            return;
        };
        if let Err(e) = w.evaluate_script(&recherche) {
            alerte!("recherche dans la page impossible : {e}");
            return;
        }
        if let Some(w) = self.webviews.get(&id) {
            let _ = w.focus();
        }
    }

    fn raccourci(&mut self, action: &str) {
        match action {
            "nouvelOnglet" => {
                // Ctrl+T : le nouvel onglet rejoint le groupe de l'onglet affiche (meme regle que
                // le « + » et la commande de la Couture).
                let fil = self.fil_affiche();
                self.ouvrir_onglet_dans(
                    urls::NOUVEL_ONGLET.to_string(),
                    Declencheur::NouvelOnglet,
                    None,
                    fil,
                );
            }
            "fermerOnglet" => {
                if let Some(id) = self.actif {
                    // Un épinglé ne part pas sur un Ctrl+W de réflexe : on le désépingle d'abord.
                    if self.trouver(id).map(|o| o.epingle).unwrap_or(false) {
                        self.signaler("Onglet épinglé : clic droit → « Désépingler » pour pouvoir le fermer.");
                    } else {
                        self.fermer_onglet(id);
                    }
                }
            }
            "reouverture" => self.rouvrir_ferme(),
            // F1 : la Notice, sur la fiche de ce qu'on regarde. Ctrl+/ : le calque des raccourcis.
            "aide" => self.commande("aide"),
            "raccourcisCalque" => self.afficher_calque_raccourcis(),
            // Navigation privee (Ctrl+Maj+N) : un fil a part, profil jetable.
            "prive" => self.ouvrir_prive(),
            "zoomPlus" => self.zoom_pas(1),
            "zoomMoins" => self.zoom_pas(-1),
            "zoomZero" => self.zoom_reinitialiser(),
            "chercherPage" => self.chercher_dans_page(),
            "favori" => self.favori_de_la_page(),
            "imprimer" => self.imprimer(),
            "recharger" => {
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    let _ = w.reload();
                }
            }
            "arret" => {
                // Pas d'API d'arret propre dans wry : on recharge la page courante, ce qui
                // interrompt un chargement en cours sans perdre l'onglet.
                if let Some(o) = self.actif.and_then(|id| self.trouver(id)) {
                    if o.chargement {
                        let url = o.url.clone();
                        if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                            let _ = charger(w, &url);
                        }
                    }
                }
            }
            "couture" => {
                if let Some(w) = &self.barre {
                    let _ = w.evaluate_script("window.trame && window.trame.focusCouture()");
                    let _ = w.focus();
                }
            }
            "trame" => self.basculer_trame(),
            "rail" => {
                self.rail_replie = !self.rail_replie;
                self.appliquer_geometrie();
                self.pousser_etat();
            }
            // Ctrl+Maj+O : le volet des favoris (comme le gestionnaire de favoris de Chrome).
            "favorisVolet" => self.volet_favoris(None),
            // Ctrl+Maj+F : le curseur dans le filtre du rail (déplié d'abord s'il était replié).
            "filtrerRail" => {
                if self.rail_replie {
                    self.rail_replie = false;
                    self.appliquer_geometrie();
                    self.pousser_etat();
                }
                if let Some(w) = &self.rail {
                    let _ = w.focus();
                    let _ = w.evaluate_script("window.trame && window.trame.focusFiltre && window.trame.focusFiltre()");
                }
            }
            "devtools" => {
                #[cfg(debug_assertions)]
                if let Some(w) = self.actif.and_then(|id| self.webviews.get(&id)) {
                    w.open_devtools();
                }
            }
            "reglages" => self.ouvrir_reglages(),
            "telechargements" => self.ouvrir_page_interne(PAGE_TELECHARGEMENTS),
            "nouveautes" => self.ouvrir_page_interne(PAGE_NOUVEAUTES),
            "ongletSuivant" | "ongletPrecedent" => {
                let ids: Vec<TabId> = self.session.onglets.iter().map(|o| o.id).collect();
                if ids.len() < 2 {
                    return;
                }
                let courant = self
                    .actif
                    .and_then(|id| ids.iter().position(|x| *x == id))
                    .unwrap_or(0);
                let suivant = if action == "ongletSuivant" {
                    (courant + 1) % ids.len()
                } else {
                    (courant + ids.len() - 1) % ids.len()
                };
                self.activer(ids[suivant]);
            }
            autre => {
                if let Some(n) = autre.strip_prefix("onglet:") {
                    if let Ok(index) = n.parse::<usize>() {
                        if let Some(id) = self.session.onglets.get(index.saturating_sub(1)).map(|o| o.id) {
                            self.activer(id);
                        }
                    }
                }
            }
        }
    }

    /// Relance Trame : un nouveau processus attend la fin de celui-ci, qui se ferme proprement
    /// (session écrite, onglets qui reviennent).
    fn redemarrer_trame(&mut self) {
        match crate::chien_de_garde::preparer_relance() {
            Ok(()) => {
                info!(
                    "redemarrage demande : nouveau Trame lance, ce processus ({}) s'arrete",
                    std::process::id()
                );
                self.quitter = true;
            }
            Err(e) => {
                alerte!("redemarrage impossible : {e}");
                self.signaler(&format!("Redémarrage impossible : {e}"));
            }
        }
        self.pousser_etat();
    }

    /// Ouvre la page de reglages : dans l'onglet courant s'il est deja interne, sinon
    /// dans un nouvel onglet — comme le fait un navigateur pour ses pages internes.
    fn ouvrir_reglages(&mut self) {
        self.ouvrir_reglages_sur(None);
    }

    /// Ouvre les réglages, éventuellement **sur une rubrique** : la page lit son `#ancre`
    /// (`reglages.html#confidentialite`). La pastille VPN de la barre s'en sert.
    fn ouvrir_reglages_sur(&mut self, rubrique: Option<&str>) {
        let page = match rubrique.filter(|r| !r.is_empty()) {
            Some(r) => format!("{PAGE_REGLAGES}#{r}"),
            None => PAGE_REGLAGES.to_string(),
        };
        self.ouvrir_page_interne(&page);
    }

    /// Ouvre une page interne : dans l'onglet affiche s'il est deja une page interne, sinon dans
    /// un nouvel onglet. Si un onglet montre deja cette page, on y va simplement.
    fn ouvrir_page_interne(&mut self, page: &str) {
        if let Some(id) = self.session.onglets.iter().find(|o| o.url == page).map(|o| o.id) {
            self.activer(id);
            return;
        }
        let deja_interne = self
            .actif
            .and_then(|id| self.trouver(id))
            .map(|o| o.interne())
            .unwrap_or(false);
        info!("page interne {page} : onglet actif {:?}, {}", self.actif, if deja_interne { "navigation sur place" } else { "nouvel onglet" });
        if deja_interne {
            self.naviguer_actif(page);
        } else {
            self.ouvrir_onglet(page.to_string(), Declencheur::NouvelOnglet, None);
        }
    }

    /// Cree le panneau de droite. `ouvrir_sur` : la page a charger d'emblee (la popup d'une
    /// extension) ; sans elle, le panneau des regles du zappeur.
    fn creer_vue_zap(&mut self, profil: Option<String>, ouvrir_sur: Option<&str>) -> Option<WebView> {
        let racine_handler = self.racine_ui();
        let geo = self.geometrie_courante();
        let proxy = self.proxy.clone();
        let p_fenetre = self.proxy.clone();
        let garde = self.garde_navigation(None);
        let mut contexte = verrou_contexte();
        let builder = self.habiller(WebViewBuilder::new_with_web_context(&mut contexte));
        let builder = match profil {
            Some(p) => {
                use wry::WebViewBuilderExtWindows;
                builder.with_profile_name(p)
            }
            None => builder,
        };
        let resultat = builder
            .with_url(ouvrir_sur.unwrap_or("trame://localhost/zap.html"))
            // Le panneau n'est pas une fenetre de navigateur : une page qui s'y ferme
            // elle-meme ne doit pas emporter la webview (voir SANS_FERMETURE).
            .with_initialization_script(SANS_FERMETURE)
            .with_bounds(geo.zap)
            .with_background_color(self.couleur_fond())
            .with_visible(false)
            .with_focused(false)
            .with_navigation_handler(garde)
            // Une popup d'extension ouverte ici peut demander `window.open` : sans ce
            // gestionnaire, WebView2 laisse la demande filer et la webview finit sur une page
            // interne morte. On la refuse, et on ouvre l'adresse dans un onglet.
            .with_new_window_req_handler(move |url, f| {
                if fenetre_extension(&url, f.size.is_some()) || fenetre_de_page(&url, f.size.is_some()) {
                    return NewWindowResponse::Allow;
                }
                let _ = p_fenetre.send_event(UserEvent::NouvelleFenetre {
                    onglet: 0,
                    url,
                });
                NewWindowResponse::Deny
            })
            .with_custom_protocol("trame".to_string(), move |_id, req| {
                protocol::repondre(&racine_handler, &req.uri().to_string())
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::Ipc {
                    source: Source::Zap,
                    corps: req.body().clone(),
                    origine: req.uri().to_string(),
                });
            })
            .build_as_child(&self.window);
        match resultat {
            Ok(w) => Some(w),
            Err(e) => {
                alerte!("panneau des regles : creation impossible ({e})");
                None
            }
        }
    }

    // ---------------------------------------------------------------- zappeur

    fn domaine_actif(&self) -> String {
        self.actif
            .and_then(|id| self.trouver(id))
            .map(|o| o.domaine())
            .unwrap_or_default()
    }

    /// CSS a appliquer sur une page : les regles de son domaine, plus les regles globales.
    fn css_zap_pour(&self, domaine: &str) -> Option<String> {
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
    fn appliquer_zap(&mut self, id: TabId) {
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
    fn dossier_telechargements(&self) -> PathBuf {
        let choisi = self.reglages.dossier_telechargements.trim();
        if !choisi.is_empty() {
            return PathBuf::from(choisi);
        }
        crate::externe::dossier_telechargements_windows()
            .unwrap_or_else(|| self.profil.dossier_telechargements())
    }

    /// Un telechargement commence : il entre en tete de liste, et l'interface le montre.
    fn telechargement_debut(&mut self, onglet: TabId, mut t: crate::telechargements::Telechargement) {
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
    fn refermer_onglet_du_telechargement(&mut self, id: u64) {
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
    fn telechargement_etat(&mut self, id: u64, termine: bool, interrompu: bool, reprenable: bool, raison: i32, recu: u64) {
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
    fn maj(&mut self, nouveaute: Option<crate::maj::Nouveaute>) {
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
    fn verifier_maj(&mut self) {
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
    fn installer_maj(&mut self) {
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
                        &cible.to_string_lossy().to_string(),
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
    fn maj_telechargee(&mut self, chemin: PathBuf, version: String) {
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
        lancer_installation(&chemin.to_string_lossy().to_string());
    }

    /// Chaque seconde, la progression des telechargements en cours.
    fn suivre_telechargements(&mut self) {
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
            }            // Le moteur oublie parfois de dire qu'il a fini (WebView2 #5638) : l'operation reste
            // « en cours » alors que tous les octets sont arrives. L'interroger n'aide pas, son
            // `State` reste bloque — mais le fichier, lui, porte la taille annoncee. Cela vaut
            // preuve : `BytesReceived` compte les octets ecrits, pas ceux en vol.
            if t.total.map_or(false, |total| total > 0 && t.recu >= total)
                && crate::telechargements::fichier_complet(&t.chemin, t.total)
            {
                clos.push((t.id, t.recu));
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
    fn telechargements_json(&self) -> Value {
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
    fn commande_telechargement(&mut self, m: &str, v: &Value) {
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
                    self.signaler("Ce téléchargement n'est plus en cours.");
                    return;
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
    fn suivre_le_son(&mut self) {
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
    fn basculer_muet(&mut self, id: TabId) {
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
    fn recevoir_compte_zap(&mut self, id: TabId, comptes: &Value) {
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

    fn ajouter_regle_zap(&mut self, domaine: String, selecteur: String, libelle: String, texte: String) {
        self.ajouter_regle_zap_action(domaine, selecteur, libelle, texte, String::new(), String::new());
    }

    /// Bouton « Annuler la dernière » : defait le dernier changement de la session — une regle
    /// ajoutee, une regle coupee ou rallumee, un prereglage coupe ou allume. Avant la 0.4.122, il ne
    /// defaisait qu'un ajout : Clement avait coupe une regle par megarde et ne savait pas la
    /// remettre (2026-12-08).
    fn annuler_derniere_regle_zap(&mut self) {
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

    fn ajouter_regle_zap_action(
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
    fn inserer_regle_zap(&mut self, regle: RegleZap) {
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
    fn zap_apercu_recu(&mut self, cle: u64, octets: Option<Vec<u8>>) {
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
    fn ecrire_apercu_zap(&self, octets: &[u8]) -> Option<String> {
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
    fn effacer_apercu_zap(&self, nom: &str) {
        if !nom.is_empty() && nom.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
            let _ = std::fs::remove_file(self.profil.racine().join("zap-apercus").join(nom));
        }
    }

    /// Pose la regle choisie dans la page : nouvelle, ou a la place de la regle `remplace`
    /// (« Rechoisir l'élément » de la fiche). Un rechoix change ce qui est vise (repere, nom,
    /// vignette) et garde ce qui a ete regle dans la fiche : action, page, site.
    fn poser_regle_choisie(&mut self, mut regle: RegleZap, remplace: Option<usize>, octets: Option<Vec<u8>>) {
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
    fn modifier_regle_zap(&mut self, v: &Value) {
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

    fn basculer_zap(&mut self) {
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
    fn volet_favoris(&mut self, ouvert: Option<bool>) {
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

    fn fermer_panneau_droit(&mut self) {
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

    // ---------------------------------------------------------------- installateur d'extensions

    /// Installe depuis une saisie libre : identifiant, ou lien de fiche du Chrome Web Store.
    fn installer_extension_magasin(&mut self, saisie: &str) {
        let Some(id) = crate::crx::identifiant(saisie) else {
            self.signaler(
                "Identifiant introuvable : collez les 32 caractères de l'extension, ou le lien \
                 de sa fiche sur le Chrome Web Store.",
            );
            return;
        };
        self.lancer_installation(installation::Demande::Magasin {
            id,
            source: "magasin".into(),
        });
    }

    // ---------------------------------------------------------------- sauvegarde du profil

    /// Lance une sauvegarde, une restauration ou un echange de favoris dans un fil annexe.
    ///
    /// Pourquoi un fil : les trois passent par le selecteur de Windows, qui **bloque** le fil
    /// appelant. Sur la boucle d'evenements, la fenetre entiere se figerait — c'est la lecon
    /// des 24 s d'installation d'uBlock Origin Lite (voir `installation.rs`).
    // ---- sauvegarde automatique (voir `sauvegarde_auto.rs`)

    /// Le dossier des sauvegardes automatiques, cree au besoin. `None` si l'utilisateur n'en a
    /// pas choisi — auquel cas **rien ne part** : on ne devine pas ou mettre une sauvegarde.
    fn dossier_sauvegardes(&mut self) -> Option<PathBuf> {
        let choisi = self.reglages.dossier_sauvegardes.trim().to_string();
        if choisi.is_empty() {
            return None;
        }
        let dossier = PathBuf::from(choisi);
        if !dossier.is_dir() {
            // Recree a la demande : un dossier choisi puis efface ne doit pas arreter
            // l'automatisation sans le dire.
            if let Err(e) = std::fs::create_dir_all(&dossier) {
                alerte!(
                    "sauvegarde automatique : dossier {} inutilisable ({e})",
                    dossier.display()
                );
                return None;
            }
        }
        Some(dossier)
    }

    /// Appele a chaque battement : ecrit la sauvegarde si elle est due.
    fn sauvegarde_auto_tick(&mut self, now: u64) {
        if !self.reglages.sauvegarde_auto_prete() || self.auto_en_cours.is_some() {
            return;
        }
        if now < self.auto_prochain_essai {
            return;
        }
        let heures = self.reglages.sauvegarde_heures_bornees();
        if !crate::sauvegarde_auto::due(self.auto_etat.derniere_ms, heures, now) {
            return;
        }
        let Some(dossier) = self.dossier_sauvegardes() else {
            // Pas de dossier utilisable : on reessaie dans une heure plutot qu'a chaque battement.
            self.auto_prochain_essai = now + 3_600_000;
            return;
        };
        let chemin = dossier.join(crate::sauvegarde_auto::nom_maintenant());
        info!("sauvegarde automatique : ecriture de {}", chemin.display());
        self.auto_en_cours = Some(chemin.clone());
        self.lancer_sauvegarde(crate::sauvegarde::Demande::Sauver {
            chemin: Some(chemin),
            contenus: crate::sauvegarde::cles_par_defaut(),
            options: Default::default(),
            nom: None,
        });
    }

    /// « Sauvegarder maintenant » : la meme chose, tout de suite, sans attendre l'echeance.
    fn sauvegarder_maintenant(&mut self) {
        if self.auto_en_cours.is_some() {
            self.signaler("Une sauvegarde automatique est déjà en cours.");
            return;
        }
        let Some(dossier) = self.dossier_sauvegardes() else {
            self.signaler("Choisissez d'abord un dossier de sauvegarde.");
            return;
        };
        let chemin = dossier.join(crate::sauvegarde_auto::nom_maintenant());
        info!("sauvegarde a la demande : ecriture de {}", chemin.display());
        self.auto_en_cours = Some(chemin.clone());
        self.lancer_sauvegarde(crate::sauvegarde::Demande::Sauver {
            chemin: Some(chemin),
            contenus: crate::sauvegarde::cles_par_defaut(),
            options: Default::default(),
            nom: None,
        });
    }

    /// Fin d'une sauvegarde automatique : etat tenu a jour, rotation, et ce qu'on en dit.
    fn fin_sauvegarde_auto(&mut self, issue: crate::sauvegarde::Issue) {
        use crate::sauvegarde::Issue;
        let attendu = self.auto_en_cours.take();
        match issue {
            Issue::Sauvegardee {
                chemin,
                octets,
                contenus,
            } => {
                let nom = chemin
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.auto_etat = crate::sauvegarde_auto::Etat {
                    derniere_ms: maintenant_ms(),
                    fichier: nom.clone(),
                    erreur: String::new(),
                    effaces: 0,
                };
                // La rotation ne vient qu'APRES une ecriture reussie : un echec ne doit pas
                // emporter les archives precedentes.
                if let Some(dossier) = chemin.parent() {
                    let (effacees, _) =
                        crate::sauvegarde_auto::epurer(dossier, self.reglages.sauvegarde_garder_bornees());
                    self.auto_etat.effaces = effacees;
                    if effacees > 0 {
                        info!("sauvegarde automatique : {effacees} ancienne(s) archive(s) effacee(s)");
                    }
                }
                if let Err(e) = crate::sauvegarde_auto::ecrire(self.profil.racine(), &self.auto_etat) {
                    alerte!("sauvegarde automatique : etat non ecrit ({e})");
                }
                info!(
                    "sauvegarde automatique faite : {contenus} contenu(s), {octets} octets -> {}",
                    chemin.display()
                );
                self.signaler(&format!(
                    "Sauvegarde automatique — {:.0} Ko : {nom}",
                    octets as f64 / 1024.0
                ));
            }
            Issue::Echec(motif) => {
                self.auto_etat.erreur = motif.clone();
                let _ = crate::sauvegarde_auto::ecrire(self.profil.racine(), &self.auto_etat);
                alerte!(
                    "sauvegarde automatique : echec ({motif}) — cible {}, nouvel essai dans une heure",
                    attendu.map(|c| c.display().to_string()).unwrap_or_default()
                );
                self.signaler(&format!("Sauvegarde automatique impossible : {motif}"));
                self.auto_prochain_essai = maintenant_ms() + 3_600_000;
            }
            Issue::Annulee => {
                info!("sauvegarde automatique annulee");
                self.auto_prochain_essai = maintenant_ms() + 3_600_000;
            }
            autre => info!("sauvegarde automatique : issue inattendue {autre:?}"),
        }
        self.pousser_etat();
    }

    /// Duplique un onglet : la meme adresse, dans le **meme fil**, juste apres l'original.
    ///
    /// L'onglet nait avec son fil impose (`ouvrir_onglet_dans`) : la webview est donc construite
    /// avec le bon profil, y compris dans un fil cloisonne ou prive.
    fn dupliquer_onglet(&mut self, id: TabId) {
        let Some((url, fil)) = self.trouver(id).map(|o| (o.url.clone(), o.fil)) else {
            return;
        };
        let nouveau = self.ouvrir_onglet_dans(url, Declencheur::Lien, Some(id), Some(fil));
        info!("onglet {id} duplique en {nouveau} (fil {fil})");
        self.signaler("Onglet dupliqué — même fil, juste à côté.");
    }

    /// Ouvre un lien de l'onglet `origine` dans un **nouvel onglet juste a cote** : meme fil
    /// (donc meme profil, prive ou cloisonne compris), apres l'origine et les onglets deja ouverts
    /// depuis elle. C'est le geste « je quitte le site » (`lienACote` de `ui/raccourcis.js`).
    fn ouvrir_lien_a_cote(&mut self, origine: TabId, url: String, premier_plan: bool) {
        let maintenant = maintenant_ms();
        // Une page ne peut pas ouvrir des onglets en rafale : un toutes les 300 ms au plus.
        if maintenant.saturating_sub(self.dernier_lien_a_cote) < 300 {
            return;
        }
        self.dernier_lien_a_cote = maintenant;
        let Some(fil) = self.trouver(origine).map(|o| o.fil) else {
            return;
        };
        let id = self.ouvrir_onglet_mode(url, Declencheur::Lien, Some(origine), Some(fil), premier_plan);
        if let Some(pos) = self.session.onglets.iter().position(|o| o.id == id) {
            let onglet = self.session.onglets.remove(pos);
            let mut apres = self
                .session
                .onglets
                .iter()
                .position(|o| o.id == origine)
                .map(|p| p + 1)
                .unwrap_or(self.session.onglets.len());
            // Deux liens ouverts depuis la meme page se rangent dans l'ordre des clics.
            while apres < self.session.onglets.len() && self.session.onglets[apres].parent == Some(origine) {
                apres += 1;
            }
            self.session.onglets.insert(apres, onglet);
        }
        info!(
            "onglet {origine} : lien vers {} ouvert a cote ({id}, {})",
            urls::affichage_court(&self.trouver(id).map(|o| o.url.clone()).unwrap_or_default()),
            if premier_plan { "premier plan" } else { "arriere-plan" }
        );
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Ferme tous les onglets du **meme fil**, sauf celui-ci.
    ///
    /// C'est la version utile de « fermer les autres » : fermer tout ce que le navigateur tient
    /// serait une autre action, plus dangereuse. `Ctrl+Maj+T` rouvre ce qui vient d'etre ferme.
    fn fermer_autres_onglets(&mut self, id: TabId) {
        let Some(fil) = self.trouver(id).map(|o| o.fil) else {
            return;
        };
        let autres: Vec<TabId> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.fil == fil && o.id != id && !o.epingle)
            .map(|o| o.id)
            .collect();
        let n = autres.len();
        for autre in autres {
            self.fermer_onglet(autre);
        }
        if n > 0 {
            info!("onglet {id} : {n} autre(s) onglet(s) du fil {fil} ferme(s)");
            self.signaler(&format!("{n} onglet(s) fermé(s) — Ctrl+Maj+T les rouvre."));
            self.marquer_modifie();
            self.pousser_etat();
        }
    }

    /// Vrai si ce fil est une navigation privee.
    fn fil_est_prive(&self, fil: ThreadId) -> bool {        self.session
            .fils
            .iter()
            .find(|f| f.id == fil)
            .map(|f| f.prive)
            .unwrap_or(false)
    }

    /// Vrai si cet onglet vit dans une navigation privee (donc : rien ne se garde).
    fn onglet_prive(&self, onglet: TabId) -> bool {
        self.trouver(onglet)
            .map(|o| self.fil_est_prive(o.fil))
            .unwrap_or(false)
    }

    /// Le fil prive de la session, s'il existe encore.
    fn fil_prive(&self) -> Option<ThreadId> {
        self.session.fils.iter().find(|f| f.prive).map(|f| f.id)
    }

    /// Ouvre un onglet en **navigation privee** : un fil a part, un profil WebView2 jetable
    /// (cookies et connexions propres, effaces a la fermeture), des onglets jamais ecrits dans
    /// la session, et rien dans l'historique ni dans la memoire de lecture.
    fn ouvrir_prive(&mut self) {
        let fil = match self.fil_prive() {
            Some(f) => f,
            None => {
                let id = self.prochain_id_fil();
                self.session.fils.push(Fil::prive(id, maintenant_ms()));
                info!("navigation privee : fil {id} (profil WebView2 jetable)");
                id
            }
        };
        // L'onglet nait DIRECTEMENT dans le fil prive : sa webview est creee plus bas, avec le
        // profil jetable. Le deplacer apres coup le laisserait dans le profil principal.
        let onglet = self.ouvrir_onglet_dans(
            urls::NOUVEL_ONGLET.to_string(),
            Declencheur::Saisie,
            None,
            Some(fil),
        );
        self.activer(onglet);
        self.signaler("Navigation privée : onglets, cookies et historique disparaissent à la fermeture.");
        self.marquer_modifie();
        self.pousser_etat();
    }

    /// Efface les profils prives une fois qu'aucune webview ne les tient.
    fn purger_prives(&mut self) {
        let dossier = self.profil.dossier_webview2();
        // Les webviews d'un fil prive doivent etre detruites AVANT : un dossier ouvert par le
        // moteur ne se laisse pas effacer.
        purger_profils_prives(&dossier);
    }

    fn lancer_sauvegarde(&mut self, demande: crate::sauvegarde::Demande) {
        // Une sauvegarde doit refleter le moment du clic. La session n'est ecrite qu'a l'arret,
        // ou toutes les 8 s par le battement (voir `tick`) : sans cette materialisation, une
        // sauvegarde faite juste apres avoir ouvert trois onglets les aurait ignores, sans que
        // rien ne le dise.
        if matches!(demande, crate::sauvegarde::Demande::Sauver { .. }) {
            self.sauver();
        }
        let racine = self.profil.racine().to_path_buf();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let issue = crate::sauvegarde::executer(&racine, demande);
            let _ = proxy.send_event(UserEvent::Sauvegarde(issue));
        });
    }

    /// Une sauvegarde, une restauration ou un import de favoris vient de se terminer.
    fn fin_sauvegarde(&mut self, issue: crate::sauvegarde::Issue) {
        use crate::sauvegarde::Issue;
        // Une sauvegarde automatique se juge autrement : elle n'a pas de clic derriere elle, donc
        // pas de message a confirmer — mais un etat a tenir a jour et une rotation a faire.
        if self.auto_en_cours.is_some() {
            return self.fin_sauvegarde_auto(issue);
        }
        match issue {
            Issue::Sauvegardee {
                chemin,
                octets,
                contenus,
            } => {
                info!(
                    "sauvegarde terminee : {contenus} contenu(s), {octets} octets -> {}",
                    chemin.display()
                );
                self.signaler(&format!(
                    "Sauvegarde de {contenus} contenu(s) — {:.0} Ko : {}",
                    octets as f64 / 1024.0,
                    chemin.display()
                ));
            }
            Issue::AConfirmer {
                chemin,
                resume,
                contenus,
                choix,
            } => {
                // Rien n'est applique ici : c'est le demarrage suivant qui le fera, une fois
                // Trame ferme (sinon la sauvegarde de sortie ecraserait `session.json`).
                self.restauration = Some((chemin, resume, contenus));
                self.restauration_choix = Some(choix);
                self.pousser_etat();
            }
            Issue::FavorisExportes { chemin, nombre } => {
                self.signaler(&format!(
                    "{nombre} favori(s) exporté(s) — {}. Ce fichier s'importe dans Chrome, Edge ou Firefox.",
                    chemin.display()
                ));
            }
            Issue::FavorisImportes(favoris) => {
                let (ajoutes, doublons) = crate::sauvegarde::fusionner_favoris(&mut self.favoris, favoris);
                if ajoutes > 0 {
                    self.profil
                        .sauver_liste(&self.profil.fichier_favoris(), &self.favoris);
                }
                let reste = if doublons > 0 {
                    format!(" ({doublons} déjà présent(s))")
                } else {
                    String::new()
                };
                self.signaler(&format!("{ajoutes} favori(s) importé(s){reste}."));
                self.pousser_etat();
            }
            Issue::Annulee => info!("sauvegarde : choix annule"),
            Issue::Echec(e) => {
                alerte!("sauvegarde : echec ({e})");
                self.signaler(&format!("Sauvegarde : {e}"));
            }
        }
    }

    /// Trame doit-il se fermer ? (une restauration attend le prochain demarrage)
    pub fn a_quitter(&self) -> bool {
        self.quitter
    }

    /// Lance une installation dans un fil annexe : la fenetre reste vivante pendant le
    /// telechargement et la decompression. L'issue revient en `UserEvent::Installation`.
    fn lancer_installation(&mut self, demande: installation::Demande) {
        let libelle = demande.libelle();
        if self.installations.iter().any(|l| l == &libelle) {
            self.signaler("Cette installation est déjà en cours.");
            return;
        }
        match &demande {
            installation::Demande::Magasin { .. } => {
                self.signaler("Téléchargement de l'extension depuis le Chrome Web Store…")
            }
            installation::Demande::Fichier { chemin: None, .. } => {}
            _ => self.signaler("Installation de l'extension…"),
        }
        self.installations.push(libelle.clone());
        self.pousser_etat();
        let actives = self.extensions_chrome.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let issue = installation::executer(&actives, demande);
            let _ = proxy.send_event(UserEvent::Installation { libelle, issue });
        });
    }

    /// Une installation vient de se terminer : on charge l'extension dans le moteur, sans
    /// redemarrer.
    fn fin_installation(&mut self, libelle: String, issue: installation::Issue) {
        self.installations.retain(|l| l != &libelle);
        self.invalider_extensions_chrome();
        match issue {
            installation::Issue::Installee(i) => {
                info!(
                    "extension installee : {} « {} » ({} octets, CRX v{}, source {}) -> {}",
                    i.id,
                    i.nom,
                    i.octets,
                    i.version_crx,
                    i.source,
                    i.dossier.display()
                );
                self.noms_en_attente.insert(i.id.clone(), i.nom.clone());
                self.operer_moteur(&i.id, OperationMoteur::Charger);
                // Installee depuis un fil cloisonne (« Ajouter a Chrome » sur une fiche ouverte
                // dans ce fil) : elle y est voulue, on l'y active aussi.
                let fil = self.actif.and_then(|a| self.trouver(a)).map(|o| o.fil);
                if let Some(fil) = fil.filter(|f| self.cloison_du_fil(*f).is_some()) {
                    self.cloison_extension(fil, &i.id, true);
                }
            }
            installation::Issue::Annulee => info!("choix de fichier annule"),
            installation::Issue::Echec(e) => {
                alerte!("installation impossible ({libelle}) : {e}");
                self.signaler(&format!("Installation impossible : {e}"));
            }
        }
        self.pousser_etat();
    }

    /// Aligne le moteur de WebView2 sur le disque, tout de suite.
    fn operer_moteur(&mut self, id: &str, operation: OperationMoteur) {
        if self.barre.is_none() {
            self.signaler("Le moteur d'extensions est indisponible : le changement prendra effet au redémarrage.");
            return;
        }
        let proxy = self.proxy.clone();
        let dossier = self.extensions_chrome.join(id);
        let nom = self.nom_extension_chrome(id);
        info!("moteur d'extensions : {operation:?} {id}");
        // Mesure du cout par difference : la memoire des processus d'extension maintenant, puis
        // 12 s apres l'operation (voir `memoire`).
        let allumage = match operation {
            OperationMoteur::Charger | OperationMoteur::Allumer => Some(true),
            OperationMoteur::Eteindre => Some(false),
            OperationMoteur::Retirer => None,
        };
        if let Some(allumage) = allumage {
            self.mesure_extension = Some((
                id.to_string(),
                self.derniere_mesure.extensions_mo,
                maintenant_ms(),
                allumage,
            ));
        }
        let Some(barre) = self.barre.as_ref() else { return };
        match operation {
            OperationMoteur::Charger => crate::moteur_ext::ajouter(barre, proxy, &dossier, id),
            OperationMoteur::Allumer => {
                crate::moteur_ext::allumer(barre, proxy, id, &nom, true, Some(&dossier))
            }
            OperationMoteur::Eteindre => {
                crate::moteur_ext::allumer(barre, proxy, id, &nom, false, None)
            }
            OperationMoteur::Retirer => crate::moteur_ext::retirer(barre, proxy, id, &nom),
        }
    }

    /// Eteint une extension Chrome : son dossier part dans les desactivees (ce qui fait foi au
    /// demarrage suivant) et le moteur l'eteint tout de suite, en gardant ses donnees. Son
    /// epinglage est garde : il reviendra a la reactivation, comme dans Chrome.
    fn desactiver_chrome(&mut self, id: &str) {
        // Le nom se lit AVANT le deplacement : apres, le dossier n'est plus parmi les actives.
        let nom = self.nom_extension_chrome(id);
        self.noms_en_attente.insert(id.to_string(), nom);
        let dossiers = self.dossiers_extensions_chrome();
        match extensions_chrome::desactiver(&dossiers, id) {
            Ok(()) => {
                crate::sans_echec::oublier_activation(self.profil.racine(), id);
                self.fermer_panneau_si_extension(id);
                // En mode sans échec, le moteur tourne sans extensions : le dossier déplacé suffit,
                // le moteur ne la chargera plus au prochain démarrage.
                if crate::sans_echec::actif().is_none() {
                    self.operer_moteur(id, OperationMoteur::Eteindre);
                    self.recharger_dans_cloisons(id);
                }
            }
            Err(e) => self.signaler(&format!("Désactivation impossible : {e}")),
        }
        self.invalider_extensions_chrome();
        self.pousser_etat();
    }

    fn reactiver_chrome(&mut self, id: &str) {
        let dossiers = self.dossiers_extensions_chrome();
        match extensions_chrome::reactiver(&dossiers, id) {
            Ok(()) => {
                self.invalider_extensions_chrome();
                if crate::sans_echec::actif().is_none() {
                    // Si Trame plante juste après, le mode sans échec la nommera.
                    let nom = self.nom_extension_chrome(id);
                    crate::sans_echec::noter_activation(self.profil.racine(), id, &nom);
                    self.operer_moteur(id, OperationMoteur::Allumer);
                    self.recharger_dans_cloisons(id);
                }
            }
            Err(e) => self.signaler(&format!("Réactivation impossible : {e}")),
        }
        self.invalider_extensions_chrome();
        self.pousser_etat();
    }

    // ---------------------------------------------------------------- fils cloisonnes

    fn cloison_du_fil(&self, fil: ThreadId) -> Option<Cloison> {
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
    fn dossier_extension(&self, id: &str) -> Option<PathBuf> {
        let dossiers = self.dossiers_extensions_chrome();
        [dossiers.active.join(id), dossiers.desactivees().join(id)]
            .into_iter()
            .find(|d| d.join("manifest.json").is_file())
    }

    fn gerees(&self, ids: &[String]) -> Vec<crate::moteur_ext::Geree> {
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
    fn aligner_cloison_sur(&self, webview: &WebView, cloison: &Cloison) {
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
    fn webview_de_cloison(&self, fil: ThreadId) -> Option<&WebView> {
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

    fn aligner_cloison(&self, fil: ThreadId) {
        if let (Some(cloison), Some(w)) = (self.cloison_du_fil(fil), self.webview_de_cloison(fil)) {
            self.aligner_cloison_sur(w, &cloison);
        }
    }

    /// Recree les webviews d'un fil (changement de profil) : les onglets caches s'endorment, ils
    /// se rouvriront dans le bon profil au clic ; l'onglet affiche est rouvert tout de suite.
    fn recreer_webviews_du_fil(&mut self, fil: ThreadId) {
        let ids: Vec<TabId> = self
            .session
            .onglets
            .iter()
            .filter(|o| o.fil == fil && self.webviews.contains_key(&o.id))
            .map(|o| o.id)
            .collect();
        for id in &ids {
            self.webviews.remove(id);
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

    fn cloisonner_fil(&mut self, fil: ThreadId, cloisonner: bool) {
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
    fn recharger_dans_cloisons(&self, id: &str) {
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
    fn cloison_extension(&mut self, fil: ThreadId, id: &str, active: bool) {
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

    fn interroger_moteur(&self) {
        if let Some(barre) = self.barre.as_ref() {
            crate::moteur_ext::lister(barre, self.proxy.clone());
        }
    }

    /// Nom lisible d'une extension Chrome installee (le manifeste localise, pas l'identifiant).
    fn nom_extension_chrome(&self, id: &str) -> String {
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
    fn bilan_moteur(&mut self, bilan: crate::moteur_ext::Bilan) {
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
    fn recharger_page_active(&mut self) -> bool {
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
    fn liste_extensions_chrome(&self) -> Vec<Value> {
        if let Some(liste) = self.cache_extensions_chrome.borrow().as_ref() {
            return liste.clone();
        }
        let liste = extensions_chrome::lister(&self.dossiers_extensions_chrome());
        *self.cache_extensions_chrome.borrow_mut() = Some(liste.clone());
        liste
    }

    fn invalider_extensions_chrome(&self) {
        *self.cache_extensions_chrome.borrow_mut() = None;
    }

    /// Retire une extension des epingles (desinstallee, ou coupee).
    fn deplier_extension_epinglee(&mut self, id: &str) {
        let avant = self.reglages.extensions_epinglees.len();
        self.reglages.extensions_epinglees.retain(|e| e != id);
        if self.reglages.extensions_epinglees.len() != avant {
            self.profil.sauver_reglages(&self.reglages);
        }
        if self.panneau_extension.as_deref() == Some(id) {
            self.fermer_panneau_droit();
        }
    }

    fn fermer_panneau_si_extension(&mut self, id: &str) {
        if self.panneau_extension.as_deref() == Some(id) {
            self.fermer_panneau_droit();
        }
    }

    /// Ouvre la popup d'une extension epinglee dans le panneau de droite.
    fn ouvrir_popup_extension(&mut self, id: &str) {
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
        self.popup_taille = None;
        self.zap_ouvert = true;
        self.appliquer_geometrie();
        if let Some(w) = &self.zap {
            let _ = w.set_visible(true);
            let _ = w.focus();
        }
        info!("panneau droit : popup de l'extension {id}");
        self.pousser_etat();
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
    fn naviguer_panneau(&mut self, url: &str, profil: Option<&str>) -> Result<(), String> {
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
    fn clic_action_extension(&mut self, id: &str, dossier: &Path) {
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
        info!("extension {id} : clic d'action transmis pour {}", urls::affichage_court(&adresse));
    }

    /// « Effacer les cookies de ce site » (menu de la page) : cookies du site entier, stockage
    /// de l'origine affichee, puis la page est rechargee (`cookies_effaces`).
    fn effacer_cookies_site(&mut self, onglet: Option<TabId>) {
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

    fn cookies_effaces(&mut self, onglet: TabId, site: &str, nombre: usize, erreur: Option<String>) {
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

    fn recharger_onglet(&mut self, id: TabId) {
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
    fn fin_choix_zap(&mut self) {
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

    fn demarrer_selecteur(&mut self) {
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

    fn basculer_trame(&mut self) {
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
    fn extension_stockage(&mut self, source: Source, origine: &str, ext: &str, op: &str, payload: &Value) -> Value {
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
                .args(["/C", &bat.to_string_lossy().to_string()])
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

/// wry reecrit les URL du protocole personnalise sous Windows. On revient a la forme
/// `trame://localhost/...` pour que les pages internes restent reconnaissables.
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
#[derive(Clone, Copy, Debug, Default)]
struct Droits {
    apercu: bool,
    distant: bool,
    signe: bool,
    maj_proposee: bool,
    astuce_affichee: bool,
}

impl Droits {
    fn autorise(&self, m: &str) -> bool {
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

/// Inventaire des extensions Chrome presentes dans un dossier (un sous-dossier = une extension).


/// Resout une valeur de manifeste qui peut etre un jeton `__MSG_cle__`.
///
/// Un manifeste localise ne stocke pas « Bitwarden » ni sa description : il stocke
/// `__MSG_appName__` / `__MSG_extDesc__` et laisse le navigateur lire `_locales`. Sans
/// cette resolution, l'interface affichait le jeton brut a la place de la description.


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

/// Copie recursive (import d'une extension Chrome vers le profil).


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
