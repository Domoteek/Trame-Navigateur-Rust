//! Nouveautés : ce qui a changé dans Trame, version par version, lu sur GitHub.
//!
//! Chaque publication de Trame est AUSSI une release GitHub (règle de Clément du 2026-11-24,
//! `outils/release-github.mjs`), avec ses notes en français. Ce module les lit (API publique,
//! sans compte), en garde une copie dans le profil (`nouveautes.json`) pour que la page marche
//! hors ligne, et sait dire quelles versions séparent l'installée d'une version proposée.
//!
//! Il ne fait que lire. Trois usages (choix de Clément sur `docs/maquettes/nouveautes.html`,
//! variantes 1, 4 et 6) : la page `trame://localhost/nouveautes.html`, la carte « Trame est à
//! jour » au premier démarrage d'une version, et le résumé dans la proposition de mise à jour.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

/// Les releases du dépôt de Trame (les 100 dernières : une page suffit largement).
pub const SOURCE: &str = "https://api.github.com/repos/Domoteek/Trame-Navigateur-Rust/releases?per_page=100";

/// Une version publiée.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    /// « 0.4.116 » (sans le `v` de l'étiquette).
    pub version: String,
    /// Le titre court : « Amazon n'est plus voilé » (sans « Trame 0.4.116 — »).
    pub titre: String,
    /// Date de publication, ISO 8601 (telle que GitHub la donne).
    pub date: String,
    /// Les notes, en Markdown (titres, listes, gras, code).
    pub notes: String,
    /// La page de la release sur GitHub.
    pub url: String,
}

/// La copie gardée dans le profil.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Copie {
    /// Quand elle a été lue sur GitHub (ms depuis 1970), 0 si jamais.
    pub lu_ms: u64,
    pub versions: Vec<Version>,
}

/// « Trame 0.4.116 — Amazon n'est plus voilé » -> « Amazon n'est plus voilé ».
pub fn titre_court(nom: &str, version: &str) -> String {
    let t = nom.trim();
    let prefixe = format!("Trame {version}");
    let reste = t.strip_prefix(&prefixe).unwrap_or(t).trim_start();
    let reste = reste.trim_start_matches(['—', '–', '-', ':']).trim();
    if reste.is_empty() {
        return format!("Trame {version}");
    }
    // Le titre suit un tiret dans le nom de la release (« … — créer sa propre extension ») : seul,
    // il prend une majuscule.
    let mut lettres = reste.chars();
    match lettres.next() {
        Some(premiere) => premiere.to_uppercase().chain(lettres).collect(),
        None => String::new(),
    }
}

/// Lit la réponse de l'API GitHub (tableau de releases). Brouillons et préversions écartés,
/// plus récente d'abord.
pub fn lire_github(json: &str) -> Option<Vec<Version>> {
    let valeur: serde_json::Value = serde_json::from_str(json).ok()?;
    let liste = valeur.as_array()?;
    let mut versions: Vec<Version> = liste
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let version = r["tag_name"].as_str()?.trim().trim_start_matches(['v', 'V']).to_string();
            if version.is_empty() {
                return None;
            }
            let nom = r["name"].as_str().unwrap_or("");
            Some(Version {
                titre: titre_court(nom, &version),
                date: r["published_at"].as_str().unwrap_or("").to_string(),
                notes: r["body"].as_str().unwrap_or("").replace("\r\n", "\n"),
                url: r["html_url"].as_str().unwrap_or("").to_string(),
                version,
            })
        })
        .collect();
    versions.sort_by(|a, b| {
        if crate::maj::plus_recente(&a.version, &b.version) {
            std::cmp::Ordering::Less
        } else if crate::maj::plus_recente(&b.version, &a.version) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    Some(versions)
}

/// Les versions plus récentes que `installee`, jusqu'à `disponible` comprise (plus récente
/// d'abord) : ce que la mise à jour apporterait.
pub fn entre<'a>(versions: &'a [Version], installee: &str, disponible: &str) -> Vec<&'a Version> {
    versions
        .iter()
        .filter(|v| crate::maj::plus_recente(&v.version, installee) && !crate::maj::plus_recente(&v.version, disponible))
        .collect()
}

/// La copie du profil (vide si absente ou illisible).
pub fn charger(chemin: &Path) -> Copie {
    std::fs::read_to_string(chemin)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Écrit la copie du profil.
pub fn sauver(chemin: &Path, copie: &Copie) {
    if let Ok(texte) = serde_json::to_string(copie) {
        if let Err(e) = crate::profile::ecrire_atomique(chemin, &texte) {
            crate::alerte!("nouveautes : copie non ecrite ({e})");
        }
    }
}

/// Lit les notes sur GitHub (`curl.exe`, comme `maj::verifier`). `TRAME_NOUVEAUTES_SOURCE`
/// (bancs d'essai) : un fichier JSON local de même forme, ou une autre adresse.
pub fn telecharger() -> Option<Vec<Version>> {
    let source = std::env::var("TRAME_NOUVEAUTES_SOURCE").unwrap_or_else(|_| SOURCE.to_string());
    let texte = if source.starts_with("http") {
        use std::os::windows::process::CommandExt;
        let sortie = Command::new("curl")
            .args(["-s", "--max-time", "10", "-H", "Accept: application/vnd.github+json", "-A", "Trame", &source])
            .creation_flags(crate::systeme::SANS_CONSOLE)
            .output()
            .ok()?;
        if !sortie.status.success() {
            crate::alerte!("nouveautes : GitHub n'a pas repondu (curl)");
            return None;
        }
        String::from_utf8_lossy(&sortie.stdout).into_owned()
    } else {
        std::fs::read_to_string(&source).ok()?
    };
    let versions = lire_github(&texte);
    match &versions {
        Some(v) => crate::info!("nouveautes : {} version(s) lue(s) sur GitHub", v.len()),
        None => crate::alerte!("nouveautes : reponse de GitHub illisible ({} octets)", texte.len()),
    }
    versions.filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GITHUB: &str = r###"[
      {"tag_name":"v0.4.116","name":"Trame 0.4.116 — Amazon n'est plus voilé","published_at":"2026-12-07T05:39:30Z",
       "body":"## Nuit douce\r\n- a\r\n- b","html_url":"https://github.com/x/r/releases/tag/v0.4.116","draft":false,"prerelease":false},
      {"tag_name":"v0.4.9","name":"Trame 0.4.9","published_at":"2026-11-22T10:00:00Z","body":"","html_url":"u9","draft":false,"prerelease":false},
      {"tag_name":"v0.4.114","name":"Trame 0.4.114 - Nuit douce lisible","published_at":"2026-12-06T22:28:40Z","body":"x","html_url":"u114","draft":false,"prerelease":false},
      {"tag_name":"v0.4.200","name":"brouillon","published_at":"","body":"","html_url":"","draft":true,"prerelease":false},
      {"tag_name":"v0.4.115","name":"Trame 0.4.115 — créer sa propre extension","published_at":"2026-12-07T05:23:53Z","body":"y","html_url":"u115","draft":false,"prerelease":false}
    ]"###;

    #[test]
    fn lit_les_releases_de_github() {
        let v = lire_github(GITHUB).unwrap();
        let numeros: Vec<&str> = v.iter().map(|x| x.version.as_str()).collect();
        // plus recente d'abord, comparaison numerique (0.4.9 < 0.4.114), brouillon ecarte
        assert_eq!(numeros, ["0.4.116", "0.4.115", "0.4.114", "0.4.9"]);
        assert_eq!(v[0].titre, "Amazon n'est plus voilé");
        assert_eq!(v[0].notes, "## Nuit douce\n- a\n- b");
        assert_eq!(v[2].titre, "Nuit douce lisible");
        assert_eq!(v[1].titre, "Créer sa propre extension", "majuscule initiale");
        assert_eq!(v[3].titre, "Trame 0.4.9", "une release sans titre garde son numero");
        assert!(lire_github("{\"message\":\"rate limit\"}").is_none());
    }

    #[test]
    fn versions_entre_l_installee_et_la_proposee() {
        let v = lire_github(GITHUB).unwrap();
        let e: Vec<&str> = entre(&v, "0.4.114", "0.4.116").iter().map(|x| x.version.as_str()).collect();
        assert_eq!(e, ["0.4.116", "0.4.115"]);
        assert!(entre(&v, "0.4.116", "0.4.116").is_empty());
        let e: Vec<&str> = entre(&v, "0.4.114", "0.4.115").iter().map(|x| x.version.as_str()).collect();
        assert_eq!(e, ["0.4.115"]);
    }

    #[test]
    fn la_copie_se_relit() {
        let dossier = std::env::temp_dir().join(format!("trame-nouveautes-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dossier);
        let chemin = dossier.join("nouveautes.json");
        let copie = Copie { lu_ms: 42, versions: lire_github(GITHUB).unwrap() };
        sauver(&chemin, &copie);
        assert_eq!(charger(&chemin), copie);
        assert_eq!(charger(&dossier.join("absent.json")), Copie::default());
        let _ = std::fs::remove_dir_all(&dossier);
    }
}
