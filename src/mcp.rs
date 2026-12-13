//! Serveur MCP (Model Context Protocol) — **ce que l'IA peut lire de Trame**.
//!
//! Demande de Clément du 2026-12-13 : « pour Trame, est-ce qu'on peut faciliter l'utilisation de
//! l'IA ? » — réponse retenue : Trame sert l'IA, l'IA ne s'installe pas dans Trame. Un fil
//! d'attention est déjà un contexte trié ; il manquait de le rendre lisible par un agent.
//!
//! ## Ce que ce module fait, et surtout ce qu'il ne fait pas
//!
//! Il tient **un seul port**, sur la boucle locale, et répond en JSON-RPC 2.0 au sous-ensemble
//! d'appels qu'un client MCP utilise pour lire des outils : `initialize`, `tools/list`,
//! `tools/call`, `ping`. Rien d'autre n'est implémenté, et rien n'est annoncé qui ne le soit
//! (même règle que `docs/FORMAT-EXTENSION.md` : une imitation partielle serait un piège).
//!
//! **Les outils de lecture n'écrivent rien** : fils, onglets, texte, mémoire de lecture,
//! capsules. Les **actions** (ouvrir, afficher, réveiller, endormir, sceller — choix « A » de
//! Clément, 2026-12-13) sont derrière un SECOND interrupteur (`mcp_actions`, éteint par défaut) :
//! un serveur local qui commande un navigateur n'est pas la même promesse qu'un serveur qui le
//! décrit. Coupées, elles ne sont même pas annoncées. Aucune ne ferme ni n'efface.
//!
//! ## Transport
//!
//! Streamable HTTP (`POST /mcp`, `Content-Type: application/json`, réponse JSON). Pas de session
//! (`Mcp-Session-Id` n'est pas émis et n'est pas exigé), pas de flux SSE : un `GET /mcp` répond
//! **405**, ce que la spécification autorise pour un serveur qui n'envoie rien de lui-même.
//! Les brouillons de lot sont acceptés dans les deux sens (tableau JSON-RPC).
//!
//! ## La garde
//!
//! Quatre verrous, chacun pour une raison distincte :
//!
//! 1. **Écoute sur 127.0.0.1 seulement** — rien n'est joignable depuis le réseau local ;
//! 2. **Jeton obligatoire** (`Authorization: Bearer …`), rangé dans `<profil>\mcp.jeton`, comparé
//!    sans sortie anticipée. Sans lui, n'importe quel programme de la session lirait toutes les
//!    pages que Clément a ouvertes ;
//! 3. **En-tête `Host` vérifié** (`127.0.0.1` ou `localhost`) : contre un rebinding DNS, une page
//!    web ne peut pas parler au serveur sous un autre nom ;
//! 4. **Éteint par défaut** (`reglages.json`, `mcp_actif`) : le port n'est même pas ouvert.
//!
//! Et deux exclusions, écrites ici et pas ailleurs : un fil **privé** n'est jamais décrit ni lu,
//! et un fil **cloisonné** ne l'est pas non plus, sauf si Clément allume `mcp_cloisons` — une
//! cloison existe précisément pour être à part.
//!
//! Mesures et choix : `docs/MCP.md`, décision `00-pilotage/decisions/2026-12-13-trame-serveur-mcp.md`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tao::event_loop::EventLoopProxy;

use crate::app::UserEvent;
use crate::info;

/// Port par défaut du serveur MCP. Choisi parce que libre : 8790 (Moli OS), 8791 (jauges
/// Rainmeter), 8730 (relais), 8740 (mémoire du hub), 8765 (JARVIS), 8770 (Signal Lab).
/// `TRAME_MCP_PORT` le remplace (bancs d'essai).
pub const PORT_DEFAUT: u16 = 8796;

/// Le seul chemin qui répond : `/mcp`.
const CHEMIN: &str = "/mcp";

/// Versions du protocole que ce serveur sait honorer. Celle du client est reprise quand elle
/// est connue ; sinon elle est reprise quand même (le sous-ensemble employé est stable), et le
/// journal le dit une fois.
const VERSIONS: [&str; 2] = ["2025-06-18", "2025-03-26"];

/// Bornes : un corps de requête au-delà d'un mégaoctet est refusé sans être lu.
const CORPS_MAX: usize = 1 << 20;
const ENTETES_MAX: usize = 64;

/// Longueur minimale d'un jeton rangé (en dessous, il est régénéré).
const JETON_MIN: usize = 16;

// ---------------------------------------------------------------------------------------------
// Ce que l'application sait répondre
// ---------------------------------------------------------------------------------------------

/// Une question qu'un outil MCP pose à l'application. Aucune ne modifie l'état.
#[derive(Clone, Debug, PartialEq)]
pub enum Requete {
    /// Version, comptes, mémoire du processus.
    Etat,
    /// Les fils d'attention.
    Fils,
    /// Les onglets, éventuellement ceux d'un seul fil.
    Onglets { fil: Option<u32> },
    /// Le texte d'un onglet réveillé (`onglet`, longueur maximale).
    Texte { onglet: u32, max: usize },
    /// Les dernières pages de la mémoire de lecture.
    Lectures { limite: usize },
    /// Recherche dans les onglets, les fils et la mémoire de lecture.
    Chercher { q: String, limite: usize },
    /// Les capsules (fils scellés), ou une seule.
    Capsules { nom: Option<String> },

    // --- Actions : seulement si « l'IA peut agir » est allumé (second interrupteur). ---
    /// Ouvrir une adresse http(s) dans un fil (celui affiché par défaut), en arrière-plan
    /// sauf `afficher`.
    Ouvrir { url: String, fil: Option<u32>, afficher: bool },
    /// Afficher un onglet (il devient l'onglet actif, réveillé au besoin).
    Afficher { onglet: u32 },
    /// Réveiller un onglet sans l'afficher (pour en lire ensuite le texte).
    Reveiller { onglet: u32 },
    /// Endormir un onglet (sa page quitte la mémoire ; l'onglet reste).
    Endormir { onglet: u32 },
    /// Sceller un fil en capsule (rien n'est fermé).
    Sceller { fil: u32 },
}

impl Requete {
    /// Vrai pour un outil qui CHANGE quelque chose dans Trame : il exige le second interrupteur.
    pub fn est_action(&self) -> bool {
        matches!(
            self,
            Requete::Ouvrir { .. }
                | Requete::Afficher { .. }
                | Requete::Reveiller { .. }
                | Requete::Endormir { .. }
                | Requete::Sceller { .. }
        )
    }

    /// Ce qu'on écrit au journal : l'outil et son argument utile, jamais le texte lu.
    pub fn resume(&self) -> String {
        match self {
            Requete::Etat => "etat".into(),
            Requete::Fils => "fils".into(),
            Requete::Onglets { fil } => match fil {
                Some(f) => format!("onglets fil={f}"),
                None => "onglets".into(),
            },
            Requete::Texte { onglet, max } => format!("texte onglet={onglet} max={max}"),
            Requete::Lectures { limite } => format!("lectures limite={limite}"),
            Requete::Chercher { q, limite } => {
                // La requête peut contenir un mot de passe tapé par erreur : elle est coupée.
                let court: String = q.chars().take(40).collect();
                format!("chercher « {court} » limite={limite}")
            }
            Requete::Capsules { nom } => match nom {
                Some(n) => format!("capsules nom={n}"),
                None => "capsules".into(),
            },
            // L'adresse ouverte est journalisée réduite à son site (comme le rapport de dépannage).
            Requete::Ouvrir { url, fil, afficher } => format!(
                "ACTION ouvrir {} fil={} afficher={afficher}",
                crate::urls::domaine_enregistrable(url),
                fil.map(|f| f.to_string()).unwrap_or_else(|| "-".into())
            ),
            Requete::Afficher { onglet } => format!("ACTION afficher onglet={onglet}"),
            Requete::Reveiller { onglet } => format!("ACTION reveiller onglet={onglet}"),
            Requete::Endormir { onglet } => format!("ACTION endormir onglet={onglet}"),
            Requete::Sceller { fil } => format!("ACTION sceller fil={fil}"),
        }
    }
}

/// La réponse de l'application : une valeur (publiée en JSON) ou un refus expliqué.
#[derive(Clone, Debug)]
pub enum Reponse {
    Valeur(Value),
    Erreur(String),
}

/// Le lien entre le fil d'écoute et la boucle d'événements de Trame.
///
/// `dialogue` ne connaît que ce trait : les tests l'implémentent avec une réponse figée, sans
/// fil, sans socket, sans fenêtre.
pub trait Correspondant {
    fn demander(&self, requete: Requete) -> Reponse;
    /// « L'IA peut agir » : sans lui, les outils d'action ne sont ni annoncés ni appelables.
    fn actions(&self) -> bool {
        false
    }
}

/// Le pont réel : un événement poussé dans la boucle, une réponse attendue avec délai.
struct Pont {
    proxy: EventLoopProxy<UserEvent>,
    actions: Arc<AtomicBool>,
}

impl Correspondant for Pont {
    fn actions(&self) -> bool {
        self.actions.load(Ordering::Relaxed)
    }

    fn demander(&self, requete: Requete) -> Reponse {
        // Le texte d'un onglet fait un aller-retour avec le moteur : plus long qu'une lecture
        // d'état. Au-delà, on répond qu'on n'a pas eu de réponse — jamais une valeur inventée.
        let delai = match requete {
            Requete::Texte { .. } => Duration::from_secs(20),
            _ => Duration::from_secs(8),
        };
        let resume = requete.resume();
        let (tx, rx) = std::sync::mpsc::channel();
        if self
            .proxy
            .send_event(UserEvent::Mcp { demande: requete, repondre: tx })
            .is_err()
        {
            info!("mcp : {resume} -> Trame ne recoit plus d'evenements");
            return Reponse::Erreur("Trame ne peut plus répondre (fenêtre fermée ?)".into());
        }
        match rx.recv_timeout(delai) {
            Ok(reponse) => {
                let bilan = match &reponse {
                    Reponse::Valeur(v) => {
                        let n = serde_json::to_string(v).map(|t| t.chars().count()).unwrap_or(0);
                        format!("{n} caracteres")
                    }
                    Reponse::Erreur(e) => format!("refus ({e})"),
                };
                info!("mcp : {resume} -> {bilan}");
                reponse
            }
            Err(_) => {
                info!("mcp : {resume} -> pas de reponse dans le delai");
                Reponse::Erreur("Trame n'a pas répondu à temps (la boucle est occupée)".into())
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Les outils annoncés
// ---------------------------------------------------------------------------------------------

/// Les noms d'outils, dans l'ordre où ils sont annoncés. Une seule liste : un outil annoncé et
/// non appelable (ou l'inverse) fait échouer un test unitaire.
pub const OUTILS: [&str; 7] = [
    "trame_etat",
    "trame_fils",
    "trame_onglets",
    "trame_texte",
    "trame_lectures",
    "trame_chercher",
    "trame_capsules",
];

/// La description des outils, telle que `tools/list` la rend.
pub fn outils() -> Value {
    json!([
        {
            "name": "trame_etat",
            "description": "Où en est Trame : version, nombre de fils et d'onglets, onglet actif, \
                            mémoire réellement consommée par le navigateur. À appeler d'abord.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "trame_fils",
            "description": "Les fils d'attention de Trame : chaque fil est un sujet, avec son \
                            nombre d'onglets, ses onglets réveillés, sa vitalité et sa dernière \
                            activité. Un fil remplace une liste d'onglets : c'est le contexte.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "trame_onglets",
            "description": "Les onglets : adresse, titre, fil, vitalité, mis de côté pour \
                            lecture, réveillé ou endormi, position de lecture. Endormi signifie \
                            que la page n'existe plus en mémoire — son texte n'est pas lisible \
                            (voir trame_texte).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fil": {"type": "integer", "minimum": 1, "description": "Ne garder que ce fil."}
                },
                "additionalProperties": false
            }
        },
        {
            "name": "trame_texte",
            "description": "Le texte d'un onglet RÉVEILLÉ (titre et contenu de la page, espaces \
                            normalisés). Refusé pour un onglet endormi (sa page n'existe plus), \
                            une page interne de Trame, ou une page qui contient un champ de mot de \
                            passe — même règle que la mémoire de lecture.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "onglet": {"type": "integer", "minimum": 1, "description": "Identifiant d'onglet (voir trame_onglets)."},
                    "max": {"type": "integer", "minimum": 500, "maximum": 40000, "description": "Longueur maximale du texte (12000 par défaut)."}
                },
                "required": ["onglet"],
                "additionalProperties": false
            }
        },
        {
            "name": "trame_lectures",
            "description": "La mémoire de lecture : les dernières pages que Clément a réellement \
                            lues, avec leur adresse, leur titre, quand, et un texte déjà \
                            condensé. Une navigation privée n'y entre jamais.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limite": {"type": "integer", "minimum": 1, "maximum": 50, "description": "Nombre de pages (10 par défaut)."}
                },
                "additionalProperties": false
            }
        },
        {
            "name": "trame_chercher",
            "description": "Cherche dans les onglets et les fils ouverts, puis dans la mémoire de \
                            lecture : c'est la Couture de Trame, sans la fenêtre. Rend des \
                            résultats classés par pertinence, vitalité et fraîcheur, avec un \
                            extrait pour la mémoire de lecture.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "q": {"type": "string", "minLength": 2, "description": "Mots à chercher."},
                    "limite": {"type": "integer", "minimum": 1, "maximum": 30, "description": "Nombre de résultats (10 par défaut)."}
                },
                "required": ["q"],
                "additionalProperties": false
            }
        },
        {
            "name": "trame_capsules",
            "description": "Les capsules : des fils scellés en JSON, avec les positions de \
                            lecture. Sans « nom », liste les capsules disponibles ; avec, rend son \
                            contenu (onglets, titres, adresses).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": {"type": "string", "description": "Nom d'une capsule (sans le .json)."}
                },
                "additionalProperties": false
            }
        }
    ])
}

/// Les outils d'action, annoncés seulement quand « l'IA peut agir » est allumé. Aucun ne ferme
/// ni n'efface : fermer est le seul geste qui perd quelque chose, il reste à Clément.
pub const OUTILS_ACTIONS: [&str; 5] = [
    "trame_ouvrir",
    "trame_afficher",
    "trame_reveiller",
    "trame_endormir",
    "trame_sceller",
];

/// Description des outils d'action.
pub fn outils_actions() -> Value {
    let onglet = json!({
        "type": "object",
        "properties": {
            "onglet": {"type": "integer", "minimum": 1, "description": "Identifiant d'onglet (voir trame_onglets)."}
        },
        "required": ["onglet"],
        "additionalProperties": false
    });
    json!([
        {
            "name": "trame_ouvrir",
            "description": "ACTION — ouvre une adresse http(s) dans un nouvel onglet. Par défaut dans \
                            le fil affiché, EN ARRIÈRE-PLAN (Clément garde sa page) ; « afficher » \
                            la montre. Jamais dans un fil privé ou cloisonné. Au plus 20 ouvertures \
                            par minute. Rend l'identifiant du nouvel onglet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "Adresse complète en http:// ou https://."},
                    "fil": {"type": "integer", "minimum": 1, "description": "Fil où ranger l'onglet (voir trame_fils)."},
                    "afficher": {"type": "boolean", "description": "Montrer l'onglet tout de suite (faux par défaut)."}
                },
                "required": ["url"],
                "additionalProperties": false
            }
        },
        {
            "name": "trame_afficher",
            "description": "ACTION — affiche un onglet à Clément (il devient l'onglet actif, réveillé \
                            au besoin). À réserver aux moments où il l'a demandé : cela change ce \
                            qu'il a sous les yeux.",
            "inputSchema": onglet.clone()
        },
        {
            "name": "trame_reveiller",
            "description": "ACTION — réveille un onglet endormi SANS l'afficher, pour pouvoir lire son \
                            texte ensuite (trame_texte, quelques secondes après).",
            "inputSchema": onglet.clone()
        },
        {
            "name": "trame_endormir",
            "description": "ACTION — endort un onglet : sa page quitte la mémoire, l'onglet reste dans \
                            son fil. Refusé pour l'onglet affiché, épinglé ou en incrustation.",
            "inputSchema": onglet
        },
        {
            "name": "trame_sceller",
            "description": "ACTION — scelle un fil en capsule (fichier du profil, lisible ensuite par \
                            trame_capsules). Ne ferme rien.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "fil": {"type": "integer", "minimum": 1, "description": "Fil à sceller (voir trame_fils)."}
                },
                "required": ["fil"],
                "additionalProperties": false
            }
        }
    ])
}

/// Une adresse qu'un agent a le droit d'ouvrir : http ou https, avec un hôte. Pas de `file:`,
/// `javascript:`, `data:`, page interne ni extension.
pub fn adresse_ouvrable(url: &str) -> Result<String, String> {
    let brut = url.trim();
    let u = url::Url::parse(brut).map_err(|_| format!("adresse illisible : « {brut} » (http(s):// complet attendu)"))?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return Err(format!("seules les adresses http(s) s'ouvrent (reçu « {}: »)", u.scheme()));
    }
    let hote = u.host_str().unwrap_or("");
    if hote.is_empty() {
        return Err("adresse sans site".into());
    }
    if hote.eq_ignore_ascii_case("trame.localhost") || hote.ends_with(".trame.localhost") {
        return Err("les pages internes de Trame ne s'ouvrent pas par l'IA".into());
    }
    Ok(u.to_string())
}

// ---------------------------------------------------------------------------------------------
// Arguments → requête
// ---------------------------------------------------------------------------------------------

fn entier(args: &Value, cle: &str) -> Result<Option<u32>, String> {
    match args.get(cle) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("« {cle} » doit être un entier positif")),
    }
}

/// Vérifie les arguments d'un outil et rend la requête. Pure : c'est ce que les tests
/// éprouvent, sans socket.
pub fn decrire_requete(nom: &str, args: &Value) -> Result<Requete, String> {
    // Un client qui envoie ses arguments sous forme de chaîne JSON ne doit pas être puni.
    let possede;
    let args = match args {
        Value::String(s) => {
            possede = serde_json::from_str::<Value>(s)
                .map_err(|_| "arguments illisibles (chaîne JSON invalide)".to_string())?;
            &possede
        }
        v => v,
    };
    if !args.is_object() && !args.is_null() {
        return Err("arguments attendus sous forme d'objet".into());
    }
    let vide = json!({});
    let args = if args.is_null() { &vide } else { args };

    match nom {
        "trame_etat" => Ok(Requete::Etat),
        "trame_fils" => Ok(Requete::Fils),
        "trame_onglets" => Ok(Requete::Onglets { fil: entier(args, "fil")? }),
        "trame_texte" => {
            let onglet = entier(args, "onglet")?.ok_or("« onglet » est obligatoire")?;
            if onglet == 0 {
                return Err("« onglet » part de 1".into());
            }
            let max = entier(args, "max")?.map(|n| n as usize).unwrap_or(12_000).clamp(500, 40_000);
            Ok(Requete::Texte { onglet, max })
        }
        "trame_lectures" => {
            let limite = entier(args, "limite")?.map(|n| n as usize).unwrap_or(10).clamp(1, 50);
            Ok(Requete::Lectures { limite })
        }
        "trame_chercher" => {
            let q = args.get("q").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if q.chars().count() < 2 {
                return Err("« q » est obligatoire (au moins deux caractères)".into());
            }
            let limite = entier(args, "limite")?.map(|n| n as usize).unwrap_or(10).clamp(1, 30);
            Ok(Requete::Chercher { q, limite })
        }
        "trame_capsules" => {
            let nom = args
                .get("nom")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string);
            Ok(Requete::Capsules { nom })
        }
        "trame_ouvrir" => {
            let url = args.get("url").and_then(Value::as_str).ok_or("« url » est obligatoire")?;
            let url = adresse_ouvrable(url)?;
            let fil = entier(args, "fil")?;
            let afficher = match args.get("afficher") {
                None | Some(Value::Null) => false,
                Some(v) => v.as_bool().ok_or("« afficher » doit être vrai ou faux")?,
            };
            Ok(Requete::Ouvrir { url, fil, afficher })
        }
        "trame_afficher" | "trame_reveiller" | "trame_endormir" => {
            let onglet = entier(args, "onglet")?.ok_or("« onglet » est obligatoire")?;
            if onglet == 0 {
                return Err("« onglet » part de 1".into());
            }
            Ok(match nom {
                "trame_afficher" => Requete::Afficher { onglet },
                "trame_reveiller" => Requete::Reveiller { onglet },
                _ => Requete::Endormir { onglet },
            })
        }
        "trame_sceller" => {
            let fil = entier(args, "fil")?.ok_or("« fil » est obligatoire")?;
            Ok(Requete::Sceller { fil })
        }
        _ => Err(format!("outil inconnu : « {nom} »")),
    }
}

// ---------------------------------------------------------------------------------------------
// JSON-RPC
// ---------------------------------------------------------------------------------------------

fn erreur(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn resultat(id: &Value, valeur: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": valeur})
}

/// Enveloppe une réponse d'outil : le texte, et `isError` quand c'est un refus.
fn resultat_outil(id: &Value, reponse: &Reponse) -> Value {
    let (texte, echec) = match reponse {
        Reponse::Valeur(Value::String(s)) => (s.clone(), false),
        Reponse::Valeur(v) => (
            serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string()),
            false,
        ),
        Reponse::Erreur(e) => (format!("Erreur : {e}"), true),
    };
    resultat(
        id,
        json!({
            "content": [{"type": "text", "text": texte}],
            "isError": echec
        }),
    )
}

/// Un message JSON-RPC → la réponse à écrire, ou `None` pour une notification (aucun corps).
///
/// C'est le cœur : il ne touche ni au réseau ni à la boucle, seulement au `Correspondant`.
pub fn dialogue(message: &Value, corr: &dyn Correspondant) -> Option<Value> {
    let Some(objet) = message.as_object() else {
        return Some(erreur(&Value::Null, -32600, "requête JSON-RPC invalide : un objet est attendu"));
    };
    let id = objet.get("id").cloned();
    let Some(methode) = objet.get("method").and_then(Value::as_str) else {
        // Pas de `method` : une RÉPONSE du client (`result` ou `error`) ne se répond pas ; un
        // objet sans `method` ni réponse, avec un identifiant, est une requête invalide ; sans
        // identifiant, silence.
        if objet.contains_key("result") || objet.contains_key("error") {
            return None;
        }
        return id.map(|i| erreur(&i, -32600, "« method » manquant"));
    };
    let methode = methode.to_string();
    let params = objet.get("params").cloned().unwrap_or(Value::Null);

    // Notification (pas d'`id`) : rien n'est renvoyé, même pour `notifications/initialized`.
    let id = id?;

    match methode.as_str() {
        "initialize" => {
            let demandee = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if demandee.is_empty() { VERSIONS[0] } else { demandee };
            if !VERSIONS.contains(&version) {
                info!("mcp : le client demande la version {version}, inconnue de Trame (reprise telle quelle)");
            }
            Some(resultat(
                &id,
                json!({
                    "protocolVersion": version,
                    // Ce qui est réellement offert : des outils, sans liste mouvante.
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {
                        "name": "trame",
                        "title": "Trame",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": if corr.actions() {
                        "Trame est le navigateur de Clément : chaque onglet appartient à un FIL \
                        d'attention, qui est le vrai contexte. Commence par trame_etat, puis \
                        trame_fils, et lis un fil plutôt que des onglets isolés. Les outils \
                        marqués ACTION changent ce que Clément voit : ouvre en arrière-plan, \
                        n'affiche que s'il l'a demandé. Rien ne se ferme par ici. Les fils privés \
                        et (sauf réglage) cloisonnés ne sont jamais décrits ni touchés."
                    } else {
                        "Trame est le navigateur de Clément : chaque onglet appartient à un FIL \
                        d'attention, qui est le vrai contexte. Commence par trame_etat, puis \
                        trame_fils, et lis un fil plutôt que des onglets isolés. Les outils sont \
                        en LECTURE SEULE : rien ne s'ouvre, rien ne se ferme. Les fils privés et \
                        (sauf réglage) cloisonnés ne sont jamais décrits."
                    }
                }),
            ))
        }
        "tools/list" => {
            let mut liste = outils().as_array().cloned().unwrap_or_default();
            if corr.actions() {
                liste.extend(outils_actions().as_array().cloned().unwrap_or_default());
            }
            Some(resultat(&id, json!({"tools": liste})))
        }
        "tools/call" => {
            let nom = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let reponse = match decrire_requete(nom, &args) {
                // Le second interrupteur se vérifie ICI, avant la boucle de Trame : une action
                // coupée n'y entre même pas (et l'application revérifie de son côté).
                Ok(requete) if requete.est_action() && !corr.actions() => Reponse::Erreur(
                    "les actions sont coupées : Clément doit allumer « L'IA peut agir » dans \
                     Réglages → Intelligence artificielle"
                        .into(),
                ),
                Ok(requete) => corr.demander(requete),
                Err(e) => Reponse::Erreur(e),
            };
            Some(resultat_outil(&id, &reponse))
        }
        "ping" => Some(resultat(&id, json!({}))),
        autre => Some(erreur(&id, -32601, &format!("méthode inconnue : {autre}"))),
    }
}

/// Un corps de requête complet (objet ou tableau) → le corps de réponse, ou `None` si tout
/// n'était que des notifications.
pub fn repondre_corps(corps: &Value, corr: &dyn Correspondant) -> Option<Value> {
    match corps {
        Value::Array(items) => {
            let reponses: Vec<Value> = items.iter().filter_map(|m| dialogue(m, corr)).collect();
            if reponses.is_empty() {
                None
            } else {
                Some(Value::Array(reponses))
            }
        }
        autre => dialogue(autre, corr),
    }
}

// ---------------------------------------------------------------------------------------------
// Jeton
// ---------------------------------------------------------------------------------------------

fn hexa(octets: &[u8]) -> String {
    let mut s = String::with_capacity(octets.len() * 2);
    for o in octets {
        s.push_str(&format!("{o:02x}"));
    }
    s
}

/// Chemin du jeton dans le profil.
pub fn fichier_jeton(racine: &Path) -> PathBuf {
    racine.join("mcp.jeton")
}

/// Le jeton rangé, s'il est assez long. Ne le journalise JAMAIS.
pub fn jeton_actuel(racine: &Path) -> Option<String> {
    let texte = std::fs::read_to_string(fichier_jeton(racine)).ok()?;
    let jeton = texte.trim().to_string();
    if jeton.len() < JETON_MIN {
        return None;
    }
    Some(jeton)
}

/// Le jeton du profil, créé au premier besoin (32 octets tirés au hasard, en hexadécimal).
pub fn jeton(racine: &Path) -> Result<String, String> {
    if let Some(j) = jeton_actuel(racine) {
        return Ok(j);
    }
    let mut octets = [0u8; 32];
    getrandom::getrandom(&mut octets).map_err(|e| format!("hasard indisponible : {e}"))?;
    let jeton = hexa(&octets);
    std::fs::write(fichier_jeton(racine), format!("{jeton}\n"))
        .map_err(|e| format!("écriture du jeton impossible : {e}"))?;
    info!("mcp : jeton cree dans {}", fichier_jeton(racine).display());
    Ok(jeton)
}

/// Comparaison à durée constante : une différence de longueur se voit, une différence de
/// contenu ne se mesure pas. Un jeton vide n'est jamais égal.
pub fn jeton_egal(attendu: &str, recu: &str) -> bool {
    if attendu.is_empty() || recu.is_empty() || attendu.len() != recu.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in attendu.bytes().zip(recu.bytes()) {
        difference |= a ^ b;
    }
    difference == 0
}

/// L'en-tête `Host` doit désigner la boucle locale : une page web ne peut pas parler au serveur
/// sous un autre nom (rebinding DNS).
pub fn hote_autorise(hote: &str) -> bool {
    let h = hote.trim().to_ascii_lowercase();
    if h.is_empty() {
        return false;
    }
    let nom = match h.rsplit_once(':') {
        Some((nom, port)) if !nom.is_empty() => {
            // Un port explicite doit être numérique (« nom:abc » n'est pas un hôte).
            if port.chars().all(|c| c.is_ascii_digit()) {
                nom
            } else {
                return false;
            }
        }
        _ => h.as_str(),
    };
    nom == "127.0.0.1" || nom == "localhost"
}

// ---------------------------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
struct Demande {
    methode: String,
    chemin: String,
    entetes: Vec<(String, String)>,
    corps: Vec<u8>,
}

fn entete<'a>(entetes: &'a [(String, String)], nom: &str) -> Option<&'a str> {
    entetes
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(nom))
        .map(|(_, v)| v.as_str())
}

fn lire_ligne<R: BufRead>(flux: &mut R) -> Result<String, String> {
    let mut brut = Vec::new();
    let lus = flux
        .by_ref()
        .take(8192)
        .read_until(b'\n', &mut brut)
        .map_err(|e| format!("lecture impossible : {e}"))?;
    if lus == 0 {
        return Err("connexion vide".into());
    }
    if !brut.ends_with(b"\n") {
        return Err("ligne d'en-tête trop longue".into());
    }
    String::from_utf8(brut).map_err(|_| "en-tête non UTF-8".into())
}

/// Lit une requête HTTP/1.1 (une seule, `Connection: close`). Toute borne franchie est une
/// erreur, jamais une troncature silencieuse.
fn lire_demande<R: BufRead>(flux: &mut R) -> Result<Demande, String> {
    let premiere = lire_ligne(flux)?.trim_end().to_string();
    let mut morceaux = premiere.split(' ');
    let methode = morceaux.next().unwrap_or("").to_string();
    let chemin = morceaux.next().unwrap_or("").to_string();
    let version = morceaux.next().unwrap_or("");
    if methode.is_empty() || chemin.is_empty() || !version.starts_with("HTTP/") {
        return Err(format!("ligne de requête invalide : « {premiere} »"));
    }
    let mut entetes = Vec::new();
    loop {
        let ligne = lire_ligne(flux)?;
        let ligne = ligne.trim_end();
        if ligne.is_empty() {
            break;
        }
        if entetes.len() >= ENTETES_MAX {
            return Err("trop d'en-têtes".into());
        }
        let Some((nom, valeur)) = ligne.split_once(':') else {
            return Err(format!("en-tête illisible : « {ligne} »"));
        };
        entetes.push((nom.trim().to_string(), valeur.trim().to_string()));
    }
    let longueur = match entete(&entetes, "content-length") {
        Some(v) => v.parse::<usize>().map_err(|_| "Content-Length illisible".to_string())?,
        None => 0,
    };
    if longueur > CORPS_MAX {
        return Err(format!("corps trop gros ({longueur} octets, maximum {CORPS_MAX})"));
    }
    let mut corps = vec![0u8; longueur];
    if longueur > 0 {
        flux.read_exact(&mut corps).map_err(|e| format!("corps incomplet : {e}"))?;
    }
    Ok(Demande { methode, chemin, entetes, corps })
}

fn repondre(flux: &mut TcpStream, statut: u16, mime: &str, corps: &[u8], entetes: &[(&str, &str)]) -> std::io::Result<()> {
    let raison = match statut {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        503 => "Service Unavailable",
        _ => "Erreur",
    };
    let mut tete = format!("HTTP/1.1 {statut} {raison}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n", corps.len());
    for (nom, valeur) in entetes {
        tete.push_str(&format!("{nom}: {valeur}\r\n"));
    }
    tete.push_str("\r\n");
    flux.write_all(tete.as_bytes())?;
    if !corps.is_empty() {
        flux.write_all(corps)?;
    }
    flux.flush()
}

/// Le service d'une connexion : une requête, une réponse, on ferme.
fn servir(
    flux: &mut TcpStream,
    jeton: &str,
    corr: &dyn Correspondant,
    actif: &AtomicBool,
) -> std::io::Result<()> {
    let _ = flux.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = flux.set_write_timeout(Some(Duration::from_secs(15)));
    let demande = {
        let clone = flux.try_clone()?;
        let mut lecteur = BufReader::new(clone);
        lire_demande(&mut lecteur)
    };
    let demande = match demande {
        Ok(d) => d,
        Err(e) => return repondre(flux, 400, "text/plain; charset=utf-8", format!("{e}\n").as_bytes(), &[]),
    };

    // 1. La porte est-elle ouverte ? (interrupteur des réglages)
    if !actif.load(Ordering::Relaxed) {
        return repondre(flux, 503, "text/plain; charset=utf-8", b"serveur MCP desactive\n", &[]);
    }
    // 2. Rebinding DNS : l'en-tête Host doit nommer la boucle locale.
    let hote = entete(&demande.entetes, "host").unwrap_or("");
    if !hote_autorise(hote) {
        info!("mcp : connexion refusee (hote « {hote} »)");
        return repondre(flux, 403, "text/plain; charset=utf-8", b"hote non autorise\n", &[]);
    }
    // 3. Un seul chemin, une seule méthode.
    if demande.chemin != CHEMIN && !demande.chemin.starts_with(&format!("{CHEMIN}?")) {
        return repondre(flux, 404, "text/plain; charset=utf-8", b"chemin inconnu\n", &[]);
    }
    if demande.methode != "POST" {
        // Pas de flux SSE (GET) ni de fin de session (DELETE) : la spécification autorise 405.
        return repondre(flux, 405, "text/plain; charset=utf-8", b"POST /mcp seulement\n", &[("Allow", "POST")]);
    }
    // 4. Le jeton.
    let recu = entete(&demande.entetes, "authorization")
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .unwrap_or("")
        .trim();
    if !jeton_egal(jeton, recu) {
        info!("mcp : jeton absent ou faux");
        return repondre(
            flux,
            401,
            "text/plain; charset=utf-8",
            b"jeton requis (Authorization: Bearer ...)\n",
            &[("WWW-Authenticate", "Bearer realm=\"trame\"")],
        );
    }

    // 5. Le corps, puis les messages qu'il contient.
    let corps: Value = match serde_json::from_slice(&demande.corps) {
        Ok(v) => v,
        Err(e) => {
            let erreur = erreur(&Value::Null, -32700, &format!("JSON illisible : {e}"));
            let texte = erreur.to_string();
            return repondre(flux, 200, "application/json", texte.as_bytes(), &[]);
        }
    };
    match repondre_corps(&corps, corr) {
        Some(valeur) => {
            let texte = valeur.to_string();
            repondre(flux, 200, "application/json", texte.as_bytes(), &[])
        }
        // Que des notifications : 202 sans corps, comme le veut le protocole.
        None => repondre(flux, 202, "application/json", b"", &[]),
    }
}

/// Ce que `demarrer` rend : le port tenu, et les deux interrupteurs à chaud (la porte, et
/// « l'IA peut agir »), que les réglages actionnent sans redémarrer.
pub struct Serveur {
    pub port: u16,
    pub actif: Arc<AtomicBool>,
    pub actions: Arc<AtomicBool>,
}

/// Démarre le serveur.
pub fn demarrer(racine: &Path, proxy: EventLoopProxy<UserEvent>, actions: bool) -> Result<Serveur, String> {
    let jeton = jeton(racine)?;
    let demande = std::env::var("TRAME_MCP_PORT").ok().and_then(|p| p.parse::<u16>().ok());
    let port_voulu = demande.filter(|p| *p > 1024).unwrap_or(PORT_DEFAUT);
    let ecoute = TcpListener::bind(("127.0.0.1", port_voulu))
        .map_err(|e| format!("écoute impossible sur 127.0.0.1:{port_voulu} ({e})"))?;
    let port = ecoute.local_addr().map(|a| a.port()).unwrap_or(port_voulu);
    let actif = Arc::new(AtomicBool::new(true));
    let drapeau = actif.clone();
    let actions = Arc::new(AtomicBool::new(actions));
    let pont = Arc::new(Pont { proxy, actions: actions.clone() });
    info!(
        "mcp : ecoute sur http://127.0.0.1:{port}{CHEMIN} ({} outils de lecture, {} d'action {}, jeton requis)",
        OUTILS.len(),
        OUTILS_ACTIONS.len(),
        if actions.load(Ordering::Relaxed) { "permises" } else { "coupees" }
    );
    std::thread::spawn(move || {
        for flux in ecoute.incoming() {
            let Ok(mut flux) = flux else { continue };
            let jeton = jeton.clone();
            let pont = pont.clone();
            let drapeau = drapeau.clone();
            std::thread::spawn(move || {
                if let Err(e) = servir(&mut flux, &jeton, pont.as_ref(), &drapeau) {
                    // Une connexion qui casse n'est pas une panne : on le note et on continue.
                    info!("mcp : connexion interrompue ({e})");
                }
            });
        }
    });
    Ok(Serveur { port, actif, actions })
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Figee(Reponse);

    impl Correspondant for Figee {
        fn demander(&self, _requete: Requete) -> Reponse {
            self.0.clone()
        }
    }

    fn demandeur_valeur() -> Figee {
        Figee(Reponse::Valeur(json!({"fils": []})))
    }

    #[test]
    fn le_jeton_se_compare_sans_piege() {
        let j = "0123456789abcdef0123456789abcdef";
        assert!(jeton_egal(j, j));
        assert!(!jeton_egal(j, "0123456789abcdef0123456789abcdee"), "un octet change");
        assert!(!jeton_egal(j, "0123456789abcdef0123456789abcde"), "plus court");
        assert!(!jeton_egal(j, ""), "vide refuse");
        assert!(!jeton_egal("", ""), "deux vides ne sont pas egaux");
    }

    #[test]
    fn un_jeton_est_cree_une_fois_puis_relu() {
        let dossier = std::env::temp_dir().join(format!("trame-mcp-jeton-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dossier);
        let premier = jeton(&dossier).expect("jeton cree");
        assert_eq!(premier.len(), 64, "32 octets en hexadecimal");
        assert_eq!(jeton(&dossier).unwrap(), premier, "le second appel relit le meme");
        assert_eq!(jeton_actuel(&dossier).as_deref(), Some(premier.as_str()));
        // Un jeton trop court est ignore et remplace : jamais un jeton faible accepte.
        std::fs::write(fichier_jeton(&dossier), "court\n").unwrap();
        assert!(jeton_actuel(&dossier).is_none());
        let remplace = jeton(&dossier).unwrap();
        assert_ne!(remplace, "court");
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn seul_l_hote_local_est_accepte() {
        assert!(hote_autorise("127.0.0.1:8796"));
        assert!(hote_autorise("localhost:8796"));
        assert!(hote_autorise("LOCALHOST"));
        assert!(hote_autorise("127.0.0.1"));
        assert!(!hote_autorise("192.168.1.10:8796"), "le reseau local n'entre pas");
        assert!(!hote_autorise("trame.local:8796"), "rebinding DNS");
        assert!(!hote_autorise("127.0.0.1.evil.com:8796"));
        assert!(!hote_autorise("localhost:abc"));
        assert!(!hote_autorise(""));
    }

    #[test]
    fn initialize_reprend_la_version_demandee() {
        let corr = demandeur_valeur();
        let reponse = dialogue(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": {"protocolVersion": "2025-03-26", "capabilities": {}}}),
            &corr,
        )
        .expect("une reponse");
        assert_eq!(reponse["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reponse["result"]["serverInfo"]["name"], "trame");
        assert_eq!(reponse["result"]["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn une_version_inconnue_est_reprise_telle_quelle() {
        let corr = demandeur_valeur();
        let reponse = dialogue(
            &json!({"jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {"protocolVersion": "2099-01-01"}}),
            &corr,
        )
        .unwrap();
        assert_eq!(reponse["result"]["protocolVersion"], "2099-01-01");
    }

    #[test]
    fn une_notification_ne_repond_rien() {
        let corr = demandeur_valeur();
        assert!(dialogue(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &corr).is_none());
        assert!(repondre_corps(&json!([{"jsonrpc": "2.0", "method": "notifications/initialized"}]), &corr).is_none());
    }

    #[test]
    fn chaque_outil_annonce_est_appelable_et_chaque_requete_a_son_outil() {
        let annonces: Vec<String> = outils()
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(annonces, OUTILS.iter().map(|n| n.to_string()).collect::<Vec<_>>(), "l'ordre et les noms annonces");

        // Les arguments minimaux de chaque outil : tous doivent decrire une requete.
        let minimaux = [
            ("trame_etat", json!({})),
            ("trame_fils", json!({})),
            ("trame_onglets", json!({})),
            ("trame_texte", json!({"onglet": 3})),
            ("trame_lectures", json!({})),
            ("trame_chercher", json!({"q": "trame"})),
            ("trame_capsules", json!({})),
        ];
        for (nom, args) in minimaux {
            assert!(decrire_requete(nom, &args).is_ok(), "l'outil {nom} doit etre appelable");
        }
        // Et l'inverse : chaque variante de Requete est couverte par un outil annonce.
        let variantes = [
            Requete::Etat,
            Requete::Fils,
            Requete::Onglets { fil: None },
            Requete::Texte { onglet: 1, max: 12_000 },
            Requete::Lectures { limite: 10 },
            Requete::Chercher { q: "x".into(), limite: 10 },
            Requete::Capsules { nom: None },
        ];
        assert_eq!(variantes.len(), OUTILS.len());
        assert!(variantes.iter().all(|r| !r.est_action()), "un outil de lecture n'est jamais une action");

        let actions: Vec<String> = outils_actions()
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(actions, OUTILS_ACTIONS.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        let minimaux = [
            ("trame_ouvrir", json!({"url": "https://example.com/"})),
            ("trame_afficher", json!({"onglet": 2})),
            ("trame_reveiller", json!({"onglet": 2})),
            ("trame_endormir", json!({"onglet": 2})),
            ("trame_sceller", json!({"fil": 1})),
        ];
        for (nom, args) in minimaux {
            let r = decrire_requete(nom, &args).unwrap_or_else(|e| panic!("{nom} : {e}"));
            assert!(r.est_action(), "{nom} est une action");
        }
    }

    struct Armee;

    impl Correspondant for Armee {
        fn demander(&self, requete: Requete) -> Reponse {
            Reponse::Valeur(json!({"fait": requete.resume()}))
        }
        fn actions(&self) -> bool {
            true
        }
    }

    fn noms_annonces(corr: &dyn Correspondant) -> Vec<String> {
        let r = dialogue(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), corr).unwrap();
        r["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn les_actions_coupees_ne_sont_ni_annoncees_ni_appelables() {
        let corr = demandeur_valeur();
        let noms = noms_annonces(&corr);
        assert_eq!(noms.len(), OUTILS.len());
        assert!(!noms.iter().any(|n| OUTILS_ACTIONS.contains(&n.as_str())));
        let r = dialogue(
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                    "params": {"name": "trame_ouvrir", "arguments": {"url": "https://example.com"}}}),
            &corr,
        )
        .unwrap();
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("coupées"));
    }

    #[test]
    fn les_actions_allumees_sont_annoncees_et_transmises() {
        let noms = noms_annonces(&Armee);
        assert_eq!(noms.len(), OUTILS.len() + OUTILS_ACTIONS.len());
        let r = dialogue(
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                    "params": {"name": "trame_endormir", "arguments": {"onglet": 4}}}),
            &Armee,
        )
        .unwrap();
        assert_eq!(r["result"]["isError"], false);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("endormir onglet=4"));
    }

    #[test]
    fn seules_les_adresses_web_s_ouvrent() {
        assert!(adresse_ouvrable("https://example.com/a?b=1").is_ok());
        assert!(adresse_ouvrable("http://127.0.0.1:8080/").is_ok());
        for refusee in [
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "chrome-extension://abc/popup.html",
            "trame://localhost/reglages.html",
            "http://trame.localhost/reglages.html",
            "example.com",
            "",
        ] {
            assert!(adresse_ouvrable(refusee).is_err(), "{refusee} doit etre refusee");
        }
        assert!(decrire_requete("trame_ouvrir", &json!({"url": "file:///C:/x"})).is_err());
        assert!(decrire_requete("trame_ouvrir", &json!({"url": "https://a.fr", "afficher": "oui"})).is_err());
        assert_eq!(
            decrire_requete("trame_ouvrir", &json!({"url": "https://a.fr", "fil": 3, "afficher": true})).unwrap(),
            Requete::Ouvrir { url: "https://a.fr/".into(), fil: Some(3), afficher: true }
        );
    }

    #[test]
    fn les_arguments_sont_verifies() {
        assert!(decrire_requete("trame_inconnu", &json!({})).is_err());
        assert!(decrire_requete("trame_texte", &json!({})).is_err(), "onglet obligatoire");
        assert!(decrire_requete("trame_texte", &json!({"onglet": 0})).is_err(), "les onglets partent de 1");
        assert!(decrire_requete("trame_texte", &json!({"onglet": "3"})).is_err(), "un entier, pas une chaine");
        assert!(decrire_requete("trame_chercher", &json!({"q": "a"})).is_err(), "deux caracteres au moins");
        // Les bornes ramenent dans le domaine au lieu de refuser.
        assert_eq!(
            decrire_requete("trame_texte", &json!({"onglet": 1, "max": 10_000_000})).unwrap(),
            Requete::Texte { onglet: 1, max: 40_000 }
        );
        assert_eq!(
            decrire_requete("trame_lectures", &json!({"limite": 0})).unwrap(),
            Requete::Lectures { limite: 1 }
        );
        // Une chaine JSON est acceptee (certains clients l'envoient ainsi).
        assert_eq!(
            decrire_requete("trame_onglets", &json!("{\"fil\": 4}")).unwrap(),
            Requete::Onglets { fil: Some(4) }
        );
    }

    #[test]
    fn un_outil_inconnu_est_un_refus_lisible() {
        let corr = demandeur_valeur();
        let reponse = dialogue(
            &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                    "params": {"name": "trame_effacer_tout", "arguments": {}}}),
            &corr,
        )
        .unwrap();
        assert_eq!(reponse["result"]["isError"], true);
        let texte = reponse["result"]["content"][0]["text"].as_str().unwrap();
        assert!(texte.contains("inconnu"), "le message dit ce qui ne va pas : {texte}");
    }

    #[test]
    fn un_appel_d_outil_rend_son_texte() {
        let corr = demandeur_valeur();
        let reponse = dialogue(
            &json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
                    "params": {"name": "trame_fils", "arguments": {}}}),
            &corr,
        )
        .unwrap();
        assert_eq!(reponse["result"]["isError"], false);
        let texte = reponse["result"]["content"][0]["text"].as_str().unwrap();
        assert!(texte.contains("\"fils\""), "le JSON de la reponse est le texte : {texte}");
    }

    #[test]
    fn une_reponse_du_client_ne_se_repond_pas() {
        let corr = demandeur_valeur();
        assert!(dialogue(&json!({"jsonrpc": "2.0", "id": 5, "result": {}}), &corr).is_none());
        assert!(dialogue(&json!({"jsonrpc": "2.0", "id": 5, "error": {"code": 1, "message": "x"}}), &corr).is_none());
        let invalide = dialogue(&json!({"jsonrpc": "2.0", "id": 6}), &corr).unwrap();
        assert_eq!(invalide["error"]["code"], -32600);
    }

    #[test]
    fn une_methode_inconnue_est_une_erreur_du_protocole() {
        let corr = demandeur_valeur();
        let reponse = dialogue(&json!({"jsonrpc": "2.0", "id": 2, "method": "resources/list"}), &corr).unwrap();
        assert_eq!(reponse["error"]["code"], -32601);
    }

    #[test]
    fn le_lot_est_accepte() {
        let corr = demandeur_valeur();
        let reponse = repondre_corps(
            &json!([
                {"jsonrpc": "2.0", "method": "notifications/initialized"},
                {"jsonrpc": "2.0", "id": 1, "method": "ping"},
                {"jsonrpc": "2.0", "id": 2, "method": "tools/list"}
            ]),
            &corr,
        )
        .unwrap();
        let lot = reponse.as_array().unwrap();
        assert_eq!(lot.len(), 2, "une notification ne produit pas de reponse");
        assert_eq!(lot[0]["id"], json!(1));
        assert_eq!(lot[1]["result"]["tools"].as_array().unwrap().len(), OUTILS.len());
    }

    fn texte(octets: &[u8]) -> Cursor<Vec<u8>> {
        Cursor::new(octets.to_vec())
    }

    #[test]
    fn une_requete_post_est_lue() {
        let brut = b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:8796\r\nAuthorization: Bearer abc\r\nContent-Length: 17\r\n\r\n{\"method\":\"ping\"}\n";
        let d = lire_demande(&mut texte(brut)).expect("requete lisible");
        assert_eq!(d.methode, "POST");
        assert_eq!(d.chemin, "/mcp");
        assert_eq!(entete(&d.entetes, "host"), Some("127.0.0.1:8796"));
        assert_eq!(entete(&d.entetes, "authorization"), Some("Bearer abc"));
        assert_eq!(d.corps.len(), 17);
    }

    #[test]
    fn un_corps_trop_gros_est_refuse_sans_etre_lu() {
        let brut = b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 999999999\r\n\r\n";
        let erreur = lire_demande(&mut texte(brut)).unwrap_err();
        assert!(erreur.contains("trop gros"), "{erreur}");
    }

    #[test]
    fn une_ligne_de_requete_absente_est_refusee() {
        assert!(lire_demande(&mut texte(b"n'importe quoi\r\n\r\n")).is_err());
        assert!(lire_demande(&mut texte(b"")).is_err());
    }
}
