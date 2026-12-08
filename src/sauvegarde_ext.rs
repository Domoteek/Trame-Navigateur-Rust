//! Les extensions Chrome dans une sauvegarde : leur liste, et leurs réglages (chiffrés).
//!
//! Demande de Clément (2026-12-08), après avoir dû effacer tout son profil : retrouver ses
//! extensions ET leur paramétrage (Bitwarden…), pouvoir en écarter une à la restauration, et
//! sortir le réglage d'une seule extension dans un fichier à part.
//!
//! - **Liste** (`extensions-chrome`) : identifiant, nom, version, provenance. Rien de secret.
//!   À la restauration, celles qui manquent et viennent du magasin sont réinstallées depuis le
//!   Chrome Web Store, une fois le moteur prêt (`extensions-a-reinstaller.json`).
//! - **Réglages** (`reglages-extensions`) : le stockage que le moteur garde pour chaque extension
//!   (`Local Extension Settings`, `Sync Extension Settings`, IndexedDB de l'extension), dans
//!   `webview2\EBWebView\Default`. Il peut contenir des jetons de connexion : il n'est emporté
//!   que chiffré par un mot de passe (`coffre.rs`). Lu pendant que Trame tourne (les fichiers
//!   LevelDB se lisent en partage ; un journal LevelDB coupé en route est toléré par le moteur),
//!   remis au démarrage suivant, AVANT le moteur, l'ancien gardé dans `avant-restauration-…`.
//!
//! Seules les extensions dont le dossier porte un identifiant du magasin (32 lettres a-p) ont
//! des réglages retrouvables : le moteur range le stockage d'une extension importée sans clé
//! sous une empreinte de son chemin, qu'on ne sait pas relier.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::carnet::{base64, debase64};
use crate::{alerte, info};

pub const CLE_LISTE: &str = "extensions-chrome";
pub const CLE_REGLAGES: &str = "reglages-extensions";
/// Dossier de préparation : les réglages déchiffrés attendent ici le démarrage suivant.
const PREPARATION: &str = "restauration-extensions";
/// Extensions à réinstaller depuis le magasin une fois le moteur prêt.
const A_REINSTALLER: &str = "extensions-a-reinstaller.json";
/// Au-delà, on refuse plutôt que d'écrire une sauvegarde de taille absurde.
const OCTETS_MAX: u64 = 200 * 1024 * 1024;

/// Le dossier du profil principal du moteur.
pub fn dossier_moteur(racine: &Path) -> PathBuf {
    racine.join("webview2").join("EBWebView").join("Default")
}

/// Où le moteur garde le stockage d'une extension (relatif au profil du moteur).
fn emplacements(id: &str) -> [String; 4] {
    [
        format!("Local Extension Settings/{id}"),
        format!("Sync Extension Settings/{id}"),
        format!("IndexedDB/chrome-extension_{id}_0.indexeddb.leveldb"),
        format!("IndexedDB/chrome-extension_{id}_0.indexeddb.blob"),
    ]
}

/// Un identifiant d'extension du magasin : 32 lettres de a à p.
pub fn identifiant_valide(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

fn dossiers_extensions(racine: &Path) -> crate::extensions_chrome::Dossiers {
    crate::extensions_chrome::Dossiers::depuis(racine.join("extensions-chrome"))
}

/// La liste des extensions Chrome du profil, telle qu'elle entre dans une sauvegarde.
pub fn lire_liste(racine: &Path, filtre: Option<&[String]>) -> Value {
    let liste: Vec<Value> = crate::extensions_chrome::lister(&dossiers_extensions(racine))
        .into_iter()
        .filter(|e| {
            let id = e["id"].as_str().unwrap_or("");
            filtre.map(|f| f.iter().any(|x| x == id)).unwrap_or(true)
        })
        .map(|e| {
            let id = e["id"].as_str().unwrap_or("").to_string();
            json!({
                "id": id,
                "nom": e["nom"],
                "version": e["version"],
                "source": e["source"],
                "actif": e["actif"],
                "reglages": identifiant_valide(&id),
            })
        })
        .collect();
    Value::Array(liste)
}

/// Les fichiers d'un dossier, chemins relatifs avec `/`. Le fichier `LOCK` de LevelDB est
/// laissé : il est vide, et le moteur le tient verrouillé.
fn fichiers(dossier: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(lecture) = fs::read_dir(dossier) else { return };
    for e in lecture.flatten() {
        let p = e.path();
        if p.is_dir() {
            fichiers(&p, base, out);
        } else if p.file_name().and_then(|n| n.to_str()) != Some("LOCK") {
            if let Ok(rel) = p.strip_prefix(base) {
                out.push((rel.to_string_lossy().replace('\\', "/"), p));
            }
        }
    }
}

/// Les réglages des extensions `ids`, chiffrés. Rend le bloc de la sauvegarde.
pub fn lire_reglages(racine: &Path, filtre: Option<&[String]>, mot_de_passe: &str) -> Result<Value, String> {
    let moteur = dossier_moteur(racine);
    let liste = lire_liste(racine, filtre);
    let mut contenu = Map::new();
    let mut resume = Vec::new();
    let mut total: u64 = 0;
    for e in liste.as_array().into_iter().flatten() {
        let id = e["id"].as_str().unwrap_or("");
        if !identifiant_valide(id) {
            continue;
        }
        let mut par_emplacement = Map::new();
        let mut octets_ext: u64 = 0;
        for (i, rel) in emplacements(id).iter().enumerate() {
            let dossier = moteur.join(rel);
            let mut liste_fichiers = Vec::new();
            fichiers(&dossier, &dossier, &mut liste_fichiers);
            if liste_fichiers.is_empty() {
                continue;
            }
            let mut objet = Map::new();
            for (nom, chemin) in liste_fichiers {
                let octets = fs::read(&chemin).map_err(|e| format!("{} illisible ({e})", chemin.display()))?;
                octets_ext += octets.len() as u64;
                objet.insert(nom, Value::String(base64(&octets)));
            }
            par_emplacement.insert(i.to_string(), Value::Object(objet));
        }
        total += octets_ext;
        if total > OCTETS_MAX {
            return Err(format!("réglages des extensions trop lourds (plus de {} Mo)", OCTETS_MAX / 1024 / 1024));
        }
        if !par_emplacement.is_empty() {
            contenu.insert(id.to_string(), Value::Object(par_emplacement));
            resume.push(json!({ "id": id, "nom": e["nom"], "octets": octets_ext }));
        }
    }
    let clair = serde_json::to_vec(&Value::Object(contenu)).map_err(|e| format!("sérialisation impossible : {e}"))?;
    let coffre = crate::coffre::chiffrer(&clair, mot_de_passe)?;
    info!("sauvegarde : reglages de {} extension(s), {total} octets, chiffres", resume.len());
    Ok(json!({ "extensions": resume, "coffre": coffre }))
}

/// Un chemin relatif venu d'une archive : jamais de sortie du dossier visé.
fn relatif_sur(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains(':')
        && !rel.starts_with('/')
        && rel.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains('\\'))
}

/// Déchiffre le bloc et prépare, pour le démarrage suivant, les réglages des extensions `ids`.
/// Rend le nombre d'extensions préparées. Un mauvais mot de passe ne touche à rien.
pub fn preparer(racine: &Path, bloc: &Value, mot_de_passe: &str, ids: Option<&[String]>) -> Result<usize, String> {
    let clair = crate::coffre::dechiffrer(&bloc["coffre"], mot_de_passe)?;
    let contenu: Value = serde_json::from_slice(&clair).map_err(|_| "contenu déchiffré illisible".to_string())?;
    let preparation = racine.join(PREPARATION);
    let _ = fs::remove_dir_all(&preparation);
    let mut n = 0;
    for (id, emplacements_ext) in contenu.as_object().into_iter().flatten() {
        if !identifiant_valide(id) || !ids.map(|f| f.iter().any(|x| x == id)).unwrap_or(true) {
            continue;
        }
        let noms = emplacements(id);
        for (indice, objet) in emplacements_ext.as_object().into_iter().flatten() {
            let Some(rel) = indice.parse::<usize>().ok().and_then(|i| noms.get(i)) else { continue };
            for (nom, donnees) in objet.as_object().into_iter().flatten() {
                if !relatif_sur(nom) {
                    alerte!("restauration : chemin refusé dans les réglages de {id} ({nom})");
                    continue;
                }
                let Some(octets) = donnees.as_str().and_then(debase64) else { continue };
                let cible = preparation.join(id).join(rel).join(nom);
                if let Some(p) = cible.parent() {
                    fs::create_dir_all(p).map_err(|e| format!("préparation impossible : {e}"))?;
                }
                fs::write(&cible, octets).map_err(|e| format!("préparation impossible : {e}"))?;
            }
        }
        n += 1;
    }
    Ok(n)
}

/// Au démarrage, avant le moteur : remet les réglages préparés. L'ancien stockage de chaque
/// extension part dans `garde` (jamais effacé). Rend les identifiants remis.
pub fn appliquer_preparation(racine: &Path, garde: &Path) -> Result<Vec<String>, String> {
    let preparation = racine.join(PREPARATION);
    if !preparation.is_dir() {
        return Ok(Vec::new());
    }
    // Un moteur précédent qui s'éteint encore tiendrait ces fichiers.
    crate::profile::attendre_moteur_libre(&racine.join("webview2"));
    let moteur = dossier_moteur(racine);
    let mut faits = Vec::new();
    let lecture = fs::read_dir(&preparation).map_err(|e| format!("préparation illisible : {e}"))?;
    for entree in lecture.flatten() {
        let id = entree.file_name().to_string_lossy().to_string();
        if !identifiant_valide(&id) {
            continue;
        }
        for rel in emplacements(&id) {
            let source = entree.path().join(&rel);
            let cible = moteur.join(&rel);
            if cible.exists() {
                let abri = garde.join("webview2").join(&rel);
                if let Some(p) = abri.parent() {
                    fs::create_dir_all(p).map_err(|e| format!("abri impossible : {e}"))?;
                }
                fs::rename(&cible, &abri).map_err(|e| format!("ancien stockage de {id} impossible à mettre de côté ({e})"))?;
            }
            if source.is_dir() {
                if let Some(p) = cible.parent() {
                    fs::create_dir_all(p).map_err(|e| format!("dossier impossible : {e}"))?;
                }
                fs::rename(&source, &cible)
                    .or_else(|_| crate::ressources::copier_arbre(&source, &cible))
                    .map_err(|e| format!("réglages de {id} impossibles à poser ({e})"))?;
            }
        }
        faits.push(id);
    }
    let _ = fs::remove_dir_all(&preparation);
    Ok(faits)
}

/// Note les extensions de la liste à réinstaller depuis le magasin (celles qui manquent).
/// Rend (à réinstaller, impossibles car pas du magasin).
pub fn noter_a_reinstaller(racine: &Path, liste: &Value, ids: Option<&[String]>) -> (usize, Vec<String>) {
    let presentes: Vec<String> = crate::extensions_chrome::lister(&dossiers_extensions(racine))
        .iter()
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    let mut a_faire = Vec::new();
    let mut impossibles = Vec::new();
    for e in liste.as_array().into_iter().flatten() {
        let id = e["id"].as_str().unwrap_or("");
        if id.is_empty() || presentes.iter().any(|p| p == id) || !ids.map(|f| f.iter().any(|x| x == id)).unwrap_or(true) {
            continue;
        }
        if e["source"].as_str() == Some("magasin") && identifiant_valide(id) {
            a_faire.push(json!({ "id": id, "nom": e["nom"], "actif": e["actif"] }));
        } else {
            impossibles.push(e["nom"].as_str().unwrap_or(id).to_string());
        }
    }
    let n = a_faire.len();
    if n > 0 {
        let _ = crate::profile::ecrire_atomique(&racine.join(A_REINSTALLER), &Value::Array(a_faire).to_string());
    }
    (n, impossibles)
}

/// Une fois le moteur prêt : la liste à réinstaller, lue une seule fois.
pub fn prendre_a_reinstaller(racine: &Path) -> Vec<Value> {
    let chemin = racine.join(A_REINSTALLER);
    let liste = fs::read_to_string(&chemin)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let _ = fs::remove_file(&chemin);
    liste
}

#[cfg(test)]
mod tests {
    use super::*;

    const BITWARDEN: &str = "nngceckbapebfimnlniiiahkandclblb";

    fn bac(nom: &str) -> PathBuf {
        let r = std::env::temp_dir().join(format!("trame-sauv-ext-{}-{nom}", std::process::id()));
        let _ = fs::remove_dir_all(&r);
        fs::create_dir_all(&r).unwrap();
        r
    }

    fn poser_extension(racine: &Path, id: &str, nom: &str) {
        let d = racine.join("extensions-chrome").join(id);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("manifest.json"), format!(r#"{{"name":"{nom}","version":"1.0","manifest_version":3}}"#)).unwrap();
    }

    #[test]
    fn les_reglages_font_l_aller_retour_chiffres_et_choisis() {
        let source = bac("source");
        poser_extension(&source, BITWARDEN, "Bitwarden");
        poser_extension(&source, &"a".repeat(32), "Autre");
        let stockage = dossier_moteur(&source).join(format!("Local Extension Settings/{BITWARDEN}"));
        fs::create_dir_all(&stockage).unwrap();
        fs::write(stockage.join("000003.log"), b"coffre-chiffre-de-bitwarden").unwrap();
        fs::write(stockage.join("LOCK"), b"").unwrap();
        let autre = dossier_moteur(&source).join(format!("Local Extension Settings/{}", "a".repeat(32)));
        fs::create_dir_all(&autre).unwrap();
        fs::write(autre.join("CURRENT"), b"plante").unwrap();

        let bloc = lire_reglages(&source, None, "mot de passe solide").unwrap();
        assert!(!bloc.to_string().contains("coffre-chiffre"), "rien en clair dans la sauvegarde");
        assert_eq!(bloc["extensions"].as_array().unwrap().len(), 2);

        let cible = bac("cible");
        assert!(preparer(&cible, &bloc, "faux mot de passe", None).is_err());
        assert!(!cible.join(PREPARATION).exists(), "un mauvais mot de passe ne prépare rien");
        // On écarte « Autre » (celle qui fait planter) : seule Bitwarden revient.
        let n = preparer(&cible, &bloc, "mot de passe solide", Some(&[BITWARDEN.to_string()])).unwrap();
        assert_eq!(n, 1);
        let ancien = dossier_moteur(&cible).join(format!("Local Extension Settings/{BITWARDEN}"));
        fs::create_dir_all(&ancien).unwrap();
        fs::write(ancien.join("vieux.log"), b"ancien").unwrap();
        let garde = cible.join("avant-restauration-essai");
        let faits = appliquer_preparation(&cible, &garde).unwrap();
        assert_eq!(faits, vec![BITWARDEN.to_string()]);
        assert_eq!(fs::read(ancien.join("000003.log")).unwrap(), b"coffre-chiffre-de-bitwarden");
        assert!(!ancien.join("LOCK").exists());
        assert!(garde.join(format!("webview2/Local Extension Settings/{BITWARDEN}/vieux.log")).exists(), "l'ancien est gardé");
        assert!(!dossier_moteur(&cible).join(format!("Local Extension Settings/{}", "a".repeat(32))).exists());
        assert!(!cible.join(PREPARATION).exists());
        let _ = fs::remove_dir_all(&source);
        let _ = fs::remove_dir_all(&cible);
    }

    #[test]
    fn un_chemin_venu_d_ailleurs_ne_sort_pas_du_dossier() {
        assert!(relatif_sur("000003.log"));
        assert!(relatif_sur("blob/1/00/01"));
        for mauvais in ["", "../x", "a/../../x", "/etc", "C:/x", "a\\..\\x", "a//b"] {
            assert!(!relatif_sur(mauvais), "{mauvais}");
        }
        assert!(identifiant_valide(BITWARDEN));
        assert!(!identifiant_valide("mon-extension"));
        assert!(!identifiant_valide(&"z".repeat(32)));
    }

    #[test]
    fn seules_les_extensions_absentes_et_du_magasin_sont_a_reinstaller() {
        let r = bac("reinstaller");
        poser_extension(&r, BITWARDEN, "Bitwarden");
        let liste = json!([
            { "id": BITWARDEN, "nom": "Bitwarden", "source": "magasin" },
            { "id": "b".repeat(32), "nom": "Joko", "source": "magasin" },
            { "id": "c".repeat(32), "nom": "Fautive", "source": "magasin" },
            { "id": "mon-extension", "nom": "Maison", "source": "fichier" },
        ]);
        let choix = vec![BITWARDEN.to_string(), "b".repeat(32), "mon-extension".to_string()];
        let (n, impossibles) = noter_a_reinstaller(&r, &liste, Some(&choix));
        assert_eq!(n, 1, "Bitwarden est déjà là, Fautive est décochée");
        assert_eq!(impossibles, vec!["Maison".to_string()]);
        let a_faire = prendre_a_reinstaller(&r);
        assert_eq!(a_faire[0]["nom"], "Joko");
        assert!(prendre_a_reinstaller(&r).is_empty(), "lue une seule fois");
        let _ = fs::remove_dir_all(&r);
    }
}
