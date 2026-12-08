//! Mode sans échec : démarrer sans les extensions Chrome quand l'une d'elles fait planter Trame.
//!
//! Demande de Clément (2026-12-08) : une extension Chrome faisait planter Trame dès le démarrage,
//! « Réparer Trame » était inaccessible (il est dans les Réglages), et il a fallu effacer tout le
//! profil. Désormais :
//!   - chaque démarrage est compté dans `demarrages.json`, et remis à zéro dès que Trame a tenu
//!     30 s ou s'est fermé proprement ; deux démarrages interrompus de suite = mode sans échec ;
//!   - Maj enfoncée au lancement, ou « Redémarrer en mode sans échec » (Dépannage), l'imposent ;
//!   - en mode sans échec, le moteur démarre sans extensions Chrome (rien n'est désinstallé) et
//!     les Réglages s'ouvrent sur la liste, pour désactiver la fautive.
//!
//! La dernière extension réactivée est notée : si Trame plante juste après, elle est nommée.

use std::path::Path;
use std::sync::OnceLock;

use serde_json::{json, Value};

use crate::info;

const FICHIER: &str = "demarrages.json";
const DEMANDE: &str = "sans-echec-demande";
/// Démarrages interrompus de suite qui déclenchent le mode sans échec.
pub const SEUIL: u64 = 2;

#[derive(Clone, Debug)]
pub struct SansEchec {
    /// Pourquoi, en une phrase pour l'interface.
    pub raison: String,
    /// L'extension réactivée juste avant les plantages, s'il y en a une : (id, nom).
    pub suspecte: Option<(String, String)>,
}

static ACTIF: OnceLock<Option<SansEchec>> = OnceLock::new();

/// Le mode de cette session (fixé une fois, au démarrage).
pub fn actif() -> Option<&'static SansEchec> {
    ACTIF.get().and_then(|o| o.as_ref())
}

fn lire(racine: &Path) -> Value {
    std::fs::read_to_string(racine.join(FICHIER))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn ecrire(racine: &Path, v: &Value) {
    let _ = crate::profile::ecrire_atomique(&racine.join(FICHIER), &v.to_string());
}

fn maj_enfoncee() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    (unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } as u16 & 0x8000) != 0
}

/// Un banc d'essai (profil jetable) ne compte pas ses démarrages : il tue Trame sans cesse.
/// `TRAME_SONDE_SANS_ECHEC=1` les fait compter quand même, pour éprouver ce module.
fn compte_actif() -> bool {
    std::env::var_os("TRAME_PROFIL").is_none() || std::env::var_os("TRAME_SONDE_SANS_ECHEC").is_some()
}

/// Décision pure : à partir du nombre de démarrages interrompus et des demandes.
pub fn decider(interrompus: u64, maj: bool, demande: bool) -> Option<String> {
    if demande {
        Some("demandé depuis Dépannage".into())
    } else if maj {
        Some("touche Maj enfoncée au lancement".into())
    } else if interrompus >= SEUIL {
        Some(format!("{interrompus} démarrages interrompus de suite"))
    } else {
        None
    }
}

/// Au démarrage, avant la création du moteur : décide du mode et compte ce démarrage.
pub fn au_demarrage(racine: &Path) -> Option<SansEchec> {
    let mut etat = lire(racine);
    let interrompus = if compte_actif() { etat["interrompus"].as_u64().unwrap_or(0) } else { 0 };
    let demande = racine.join(DEMANDE).exists();
    let _ = std::fs::remove_file(racine.join(DEMANDE));
    let maj = compte_actif() && maj_enfoncee();
    let raison = decider(interrompus, maj, demande)
        .or_else(|| std::env::var_os("TRAME_SANS_ECHEC").map(|_| "TRAME_SANS_ECHEC".into()));
    // Une réactivation que n'a suivie aucune fermeture propre (`sortie_propre` l'efface) : c'est
    // la piste la plus probable quand les démarrages se mettent à échouer.
    let suspecte = raison.as_ref().and_then(|_| {
        let a = &etat["derniere_activation"];
        let id = a["id"].as_str().filter(|s| !s.is_empty())?;
        Some((id.to_string(), a["nom"].as_str().unwrap_or(id).to_string()))
    });
    etat["interrompus"] = json!(interrompus + 1);
    etat["dernier_demarrage"] = json!(crate::log::maintenant_ms());
    ecrire(racine, &etat);
    let mode = raison.map(|raison| SansEchec { raison, suspecte });
    if let Some(m) = &mode {
        info!("mode sans echec : {} ; suspecte : {:?}", m.raison, m.suspecte);
    }
    let _ = ACTIF.set(mode.clone());
    mode
}

/// Trame a tenu (30 s) ou se ferme proprement : le compteur repart de zéro.
pub fn demarrage_tenu(racine: &Path) {
    let mut etat = lire(racine);
    if etat["interrompus"].as_u64().unwrap_or(0) == 0 {
        return;
    }
    etat["interrompus"] = json!(0);
    ecrire(racine, &etat);
}

/// Fermeture propre : le compteur repart de zéro, et la dernière réactivation est innocentée.
pub fn sortie_propre(racine: &Path) {
    let mut etat = lire(racine);
    let avant = etat.clone();
    etat["interrompus"] = json!(0);
    if let Some(o) = etat.as_object_mut() {
        o.remove("derniere_activation");
    }
    if etat != avant {
        ecrire(racine, &etat);
    }
}

/// L'extension vient d'être désactivée : elle n'est plus une piste.
pub fn oublier_activation(racine: &Path, id: &str) {
    let mut etat = lire(racine);
    if etat["derniere_activation"]["id"].as_str() == Some(id) {
        if let Some(o) = etat.as_object_mut() {
            o.remove("derniere_activation");
        }
        ecrire(racine, &etat);
    }
}

/// « Redémarrer en mode sans échec » : le prochain démarrage sera sans extensions Chrome.
pub fn demander(racine: &Path) -> Result<(), String> {
    std::fs::write(racine.join(DEMANDE), b"1").map_err(|e| format!("demande impossible : {e}"))
}

/// Une extension Chrome vient d'être réactivée : si Trame plante peu après, c'est elle.
pub fn noter_activation(racine: &Path, id: &str, nom: &str) {
    let mut etat = lire(racine);
    etat["derniere_activation"] = json!({ "id": id, "nom": nom, "quand": crate::log::maintenant_ms() });
    ecrire(racine, &etat);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deux_demarrages_interrompus_suffisent() {
        assert_eq!(decider(0, false, false), None);
        assert_eq!(decider(1, false, false), None, "un plantage isolé ne change rien");
        assert!(decider(2, false, false).unwrap().contains("2 démarrages"));
        assert!(decider(0, true, false).unwrap().contains("Maj"));
        assert!(decider(0, false, true).unwrap().contains("Dépannage"));
    }

    #[test]
    fn le_compteur_monte_puis_repart_de_zero() {
        let racine = std::env::temp_dir().join(format!("trame-sans-echec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(&racine).unwrap();
        // Hors banc : compter comme chez Clément.
        ecrire(&racine, &json!({ "interrompus": 1 }));
        let mut e = lire(&racine);
        e["interrompus"] = json!(e["interrompus"].as_u64().unwrap() + 1);
        ecrire(&racine, &e);
        assert_eq!(lire(&racine)["interrompus"], 2);
        demarrage_tenu(&racine);
        assert_eq!(lire(&racine)["interrompus"], 0);
        noter_activation(&racine, "abc", "Bitwarden");
        assert_eq!(lire(&racine)["derniere_activation"]["nom"], "Bitwarden");
        oublier_activation(&racine, "autre");
        assert!(lire(&racine)["derniere_activation"].is_object(), "une autre extension ne l'efface pas");
        sortie_propre(&racine);
        assert!(lire(&racine)["derniere_activation"].is_null(), "fermeture propre = innocentée");
        demander(&racine).unwrap();
        assert!(racine.join(DEMANDE).exists());
        let _ = std::fs::remove_dir_all(&racine);
    }
}
