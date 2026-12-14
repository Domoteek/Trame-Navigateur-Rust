//! Jeton secret des scripts que Trame pose dans les pages.
//!
//! Une page web partage son monde JavaScript avec les scripts de Trame (`ui/raccourcis.js`,
//! popup de mise a jour, astuces) et donc aussi `window.ipc`. Sans preuve, un site pouvait se
//! faire passer pour eux : ouvrir les reglages, fermer l'onglet affiche, lancer l'installation
//! d'une mise a jour (revue de securite du 2026-12-06). Les messages qui agissent sur Trame
//! portent donc ce jeton, tire au hasard a chaque lancement et ecrit dans le TEXTE des scripts
//! injectes : une page ne lit pas le source d'un script d'initialisation, ni les variables de
//! sa fermeture. Les scripts capturent aussi, avant la page, les fonctions natives qui envoient
//! le message (une page pourrait sinon les remplacer pour lire le jeton au passage).

use std::sync::OnceLock;

/// Ce que les scripts portent a la place du jeton tant qu'il n'est pas pose.
pub const MARQUE: &str = "__TRAME_JETON__";

static JETON: OnceLock<String> = OnceLock::new();

/// Le jeton de ce lancement (32 caracteres hexadecimaux).
pub fn jeton() -> &'static str {
    JETON.get_or_init(tirer)
}

/// Remplace la marque par le jeton dans un script a injecter.
pub fn poser(script: &str) -> String {
    script.replace(MARQUE, jeton())
}

/// Le message porte-t-il le bon jeton ? Comparaison en temps constant.
pub fn valide(recu: Option<&str>) -> bool {
    let Some(recu) = recu else { return false };
    let attendu = jeton().as_bytes();
    let recu = recu.as_bytes();
    if recu.len() != attendu.len() {
        return false;
    }
    recu.iter().zip(attendu).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(windows)]
pub fn tirer() -> String {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut octets = [0u8; 16];
    let ok = unsafe { BCryptGenRandom(None, &mut octets, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok();
    if !ok {
        // Jamais vu ; on ne lance pas Trame avec un jeton previsible.
        panic!("tirage du jeton impossible (BCryptGenRandom)");
    }
    octets.iter().map(|o| format!("{o:02x}")).collect()
}

#[cfg(not(windows))]
pub fn tirer() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for _ in 0..2 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_jeton_est_long_stable_et_pose() {
        let j = jeton();
        assert_eq!(j.len(), 32);
        assert!(j.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(jeton(), j, "un seul jeton par lancement");
        assert_eq!(poser("a __TRAME_JETON__ b"), format!("a {j} b"));
    }

    #[test]
    fn seul_le_bon_jeton_passe() {
        assert!(valide(Some(jeton())));
        assert!(!valide(None));
        assert!(!valide(Some("")));
        assert!(!valide(Some(MARQUE)));
        let mut faux = jeton().to_string();
        faux.replace_range(0..1, if faux.starts_with('0') { "1" } else { "0" });
        assert!(!valide(Some(&faux)));
    }
}
