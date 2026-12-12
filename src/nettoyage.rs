//! Nettoyage doux du disque (2026-12-12, plan n°2, point 4).
//!
//! Chez Clément, le profil du moteur pesait 1,2 Go, dont 190 Mo de cache web et **568 Mo de
//! « Code Cache »** (le JavaScript des sites déjà compilé). Ces deux caches se refont seuls : les
//! vider ne coûte qu'un premier chargement un peu plus lent, sans toucher aux connexions, aux
//! réglages ni aux données hors ligne des sites (Service Workers, gardés : les effacer casserait
//! le mode hors ligne de Gmail ou YouTube pour peu de place gagnée).
//!
//! Au démarrage, AVANT que le moteur ne se lance (il tiendrait ces fichiers), si les caches de
//! tous les profils du moteur (`Default`, profils des fils cloisonnés `WV2Profile_*`) dépassent
//! [`SEUIL_OCTETS`], ils sont effacés.

use std::path::{Path, PathBuf};

/// Au-delà de 1 Go de caches, on les vide au démarrage.
pub const SEUIL_OCTETS: u64 = 1024 * 1024 * 1024;

/// Les dossiers de cache des profils du moteur, sous `webview2/EBWebView/`.
pub fn dossiers_de_cache(dossier_webview2: &Path) -> Vec<PathBuf> {
    let racine = dossier_webview2.join("EBWebView");
    let Ok(entrees) = std::fs::read_dir(&racine) else { return Vec::new() };
    let mut out = Vec::new();
    for e in entrees.flatten() {
        let nom = e.file_name().to_string_lossy().to_string();
        if nom != "Default" && !nom.starts_with("WV2Profile_") {
            continue;
        }
        for cache in ["Cache", "Code Cache"] {
            let d = e.path().join(cache);
            if d.is_dir() {
                out.push(d);
            }
        }
    }
    out.sort();
    out
}

/// Taille d'un dossier, sous-dossiers compris (les liens ne sont pas suivis).
pub fn taille(chemin: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(chemin) else { return 0 };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    std::fs::read_dir(chemin)
        .map(|it| it.flatten().map(|e| taille(&e.path())).sum())
        .unwrap_or(0)
}

/// Ce que le démarrage a fait : taille des caches avant, et ce qui a été libéré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bilan {
    pub avant: u64,
    pub libere: u64,
}

/// Vide les caches s'ils dépassent `seuil`. À appeler moteur arrêté.
pub fn nettoyer_si_besoin(dossier_webview2: &Path, seuil: u64) -> Bilan {
    let dossiers = dossiers_de_cache(dossier_webview2);
    let avant: u64 = dossiers.iter().map(|d| taille(d)).sum();
    if avant <= seuil {
        return Bilan { avant, libere: 0 };
    }
    let mut libere = 0;
    for d in &dossiers {
        let t = taille(d);
        if std::fs::remove_dir_all(d).is_ok() {
            libere += t;
        }
    }
    Bilan { avant, libere }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ecrire(chemin: &Path, octets: usize) {
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        std::fs::write(chemin, vec![0u8; octets]).unwrap();
    }

    #[test]
    fn les_caches_trop_gros_partent_le_reste_reste() {
        let d = std::env::temp_dir().join(format!("trame-nettoyage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let eb = d.join("EBWebView");
        ecrire(&eb.join("Default/Cache/Cache_Data/a"), 3000);
        ecrire(&eb.join("Default/Code Cache/js/b"), 4000);
        ecrire(&eb.join("WV2Profile_cloison-81/Cache/c"), 1000);
        ecrire(&eb.join("Default/Service Worker/CacheStorage/x"), 5000); // gardé
        ecrire(&eb.join("Default/Cookies"), 10); // gardé
        ecrire(&eb.join("ShaderCache/s"), 10); // hors profil : pas touché

        assert_eq!(dossiers_de_cache(&d).len(), 3);
        // Sous le seuil : rien ne bouge.
        let b = nettoyer_si_besoin(&d, 100_000);
        assert_eq!(b, Bilan { avant: 8000, libere: 0 });
        assert!(eb.join("Default/Code Cache/js/b").exists());
        // Au-dessus : les trois caches partent, le reste reste.
        let b = nettoyer_si_besoin(&d, 5000);
        assert_eq!(b, Bilan { avant: 8000, libere: 8000 });
        assert!(!eb.join("Default/Cache").exists() && !eb.join("Default/Code Cache").exists());
        assert!(!eb.join("WV2Profile_cloison-81/Cache").exists());
        assert!(eb.join("Default/Service Worker/CacheStorage/x").exists());
        assert!(eb.join("Default/Cookies").exists());
        assert!(eb.join("ShaderCache/s").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
