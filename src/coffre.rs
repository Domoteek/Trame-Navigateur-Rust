//! Chiffrement par mot de passe des réglages d'extensions emportés dans une sauvegarde.
//!
//! Le stockage d'une extension Chrome (Bitwarden, Joko…) peut contenir des jetons de connexion :
//! il ne sort du profil que chiffré. Le mot de passe est choisi à la sauvegarde, redemandé à la
//! restauration, et **jamais gardé** par Trame.
//!
//! Clé : PBKDF2-HMAC-SHA256 (600 000 tours, sel aléatoire de 16 octets). Chiffrement :
//! XChaCha20-Poly1305 (nonce aléatoire de 24 octets) : un fichier retouché ou un mauvais mot de
//! passe est refusé, jamais lu de travers.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde_json::{json, Value};

use crate::carnet::{base64, debase64};

pub const ALGO: &str = "pbkdf2-sha256+xchacha20poly1305";
pub const TOURS: u32 = 600_000;
/// Bornes des tours lus dans un fichier : un fichier reçu ne doit pas pouvoir figer Trame.
const TOURS_MIN: u32 = 100_000;
const TOURS_MAX: u32 = 5_000_000;
/// Longueur minimale du mot de passe.
pub const LONGUEUR_MIN: usize = 8;

fn cle(mot_de_passe: &str, sel: &[u8], tours: u32) -> [u8; 32] {
    let mut cle = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(mot_de_passe.as_bytes(), sel, tours, &mut cle);
    cle
}

fn aleatoire<const N: usize>() -> Result<[u8; N], String> {
    let mut o = [0u8; N];
    getrandom::getrandom(&mut o).map_err(|e| format!("hasard indisponible : {e}"))?;
    Ok(o)
}

/// Chiffre `clair`. Rend le bloc JSON gardé dans la sauvegarde.
pub fn chiffrer(clair: &[u8], mot_de_passe: &str) -> Result<Value, String> {
    if mot_de_passe.chars().count() < LONGUEUR_MIN {
        return Err(format!("mot de passe trop court ({LONGUEUR_MIN} caractères au moins)"));
    }
    let sel = aleatoire::<16>()?;
    let nonce = aleatoire::<24>()?;
    let chiffreur = XChaCha20Poly1305::new(&cle(mot_de_passe, &sel, TOURS).into());
    let donnees = chiffreur
        .encrypt(XNonce::from_slice(&nonce), clair)
        .map_err(|_| "chiffrement impossible".to_string())?;
    Ok(json!({
        "algo": ALGO,
        "tours": TOURS,
        "sel": base64(&sel),
        "nonce": base64(&nonce),
        "donnees": base64(&donnees),
    }))
}

/// Déchiffre un bloc écrit par `chiffrer`.
pub fn dechiffrer(bloc: &Value, mot_de_passe: &str) -> Result<Vec<u8>, String> {
    if bloc["algo"].as_str() != Some(ALGO) {
        return Err("chiffrement inconnu : cette sauvegarde vient d'une autre version de Trame".into());
    }
    let tours = bloc["tours"].as_u64().unwrap_or(0) as u32;
    if !(TOURS_MIN..=TOURS_MAX).contains(&tours) {
        return Err("fichier abîmé (paramètres de chiffrement hors bornes)".into());
    }
    let lire = |champ: &str| bloc[champ].as_str().and_then(debase64).ok_or_else(|| format!("fichier abîmé ({champ})"));
    let sel = lire("sel")?;
    let nonce = lire("nonce")?;
    let donnees = lire("donnees")?;
    if nonce.len() != 24 || sel.len() < 8 {
        return Err("fichier abîmé (nonce ou sel)".into());
    }
    let chiffreur = XChaCha20Poly1305::new(&cle(mot_de_passe, &sel, tours).into());
    chiffreur
        .decrypt(XNonce::from_slice(&nonce), donnees.as_slice())
        .map_err(|_| "mot de passe incorrect, ou fichier abîmé".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_et_refus() {
        let bloc = chiffrer(b"jeton secret de Bitwarden", "un bon mot de passe").unwrap();
        assert!(!bloc.to_string().contains("jeton"), "rien en clair");
        assert_eq!(dechiffrer(&bloc, "un bon mot de passe").unwrap(), b"jeton secret de Bitwarden");
        assert!(dechiffrer(&bloc, "un autre mot de passe").is_err(), "mauvais mot de passe refusé");
        let mut abime = bloc.clone();
        let d = abime["donnees"].as_str().unwrap().to_string();
        // Un caractère VRAIMENT différent : remplacer par « A » un « A » ne retouchait rien
        // (une fois sur 64, le test échouait au hasard — vu le 2026-12-13).
        let autre = if d.starts_with('A') { 'B' } else { 'A' };
        abime["donnees"] = Value::String(format!("{autre}{}", &d[1..]));
        assert!(dechiffrer(&abime, "un bon mot de passe").is_err(), "fichier retouché refusé");
        let mut lourd = bloc.clone();
        lourd["tours"] = json!(4_000_000_000u64);
        assert!(dechiffrer(&lourd, "un bon mot de passe").is_err(), "pas de calcul démesuré");
        assert!(chiffrer(b"x", "court").is_err(), "mot de passe trop court");
    }
}
