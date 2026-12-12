//! Journal : ecrit a la fois sur stderr (mode console) et dans `profile/trame.log`.
//!
//! En release la fenetre console est masquee (cf. `main.rs`) : le fichier est alors
//! la seule trace. Le pere de ce module est une session ou une application qui ne
//! dit rien ne peut pas etre diagnostiquee.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
/// Lignes écrites depuis la dernière mesure de taille du fichier.
static DEPUIS_MESURE: AtomicU32 = AtomicU32::new(0);

/// Au-delà, `trame.log` devient `trame.log.1` (l'ancien `.1` part) et un journal neuf commence :
/// au plus ~4 Mo sur le disque. Sans plafond, le journal de Clément pesait 10 Mo le 2026-12-11
/// (181 000 lignes depuis le 22/11), dont 88 % d'une même ligne répétée.
const TAILLE_MAX: u64 = 2 * 1024 * 1024;
/// La taille n'est relue qu'une ligne sur `MESURE_TOUTES` : une lecture de métadonnées par ligne
/// serait un appel système de trop sur un chemin chaud.
const MESURE_TOUTES: u32 = 200;

/// Fait tourner le journal s'il dépasse `TAILLE_MAX`. À appeler sous le verrou.
fn tourner_si_besoin(chemin: &std::path::Path) {
    let trop_gros = std::fs::metadata(chemin).map(|m| m.len() > TAILLE_MAX).unwrap_or(false);
    if trop_gros {
        let ancien = chemin.with_extension("log.1");
        let _ = std::fs::remove_file(&ancien);
        let _ = std::fs::rename(chemin, &ancien);
    }
}

/// Horodatage lisible `AAAAMMJJ-HHMMSS` en heure locale approchee (UTC+offset systeme).
pub fn horodatage() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let secs = ms / 1000;
    // Decalage local via la crate standard : on se contente d'un calcul UTC + decalage
    // fourni par `chrono`-free : on lit TZ via l'API Windows n'est pas disponible ici,
    // donc on affiche l'heure UTC en clair quand le decalage est inconnu.
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02}Z")
}

/// Millisecondes depuis l'epoque Unix.
pub fn maintenant_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Fixe le fichier de journal (appele une fois au demarrage).
pub fn init(chemin: PathBuf) {
    {
        let _garde = LOCK.lock();
        tourner_si_besoin(&chemin);
    }
    let _ = LOG_PATH.set(chemin);
    // Une panique n'ecrit que sur stderr, et la version release n'a pas de console (fenetre
    // console masquee, cf. `main.rs`) : le 2026-11-22, le plantage au reduire n'a laisse
    // **aucune** trace dans le journal — il a fallu relancer le binaire en capturant stderr
    // pour lire « min > max ». Le crochet de panique ecrit donc dans le journal, en plus de
    // ce que le crochet par defaut fait (stderr, et le cas echeant `RUST_BACKTRACE`).
    let defaut = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panique| {
        ecrire(&format!(
            "[{}] !! PANIQUE : {}",
            horodatage(),
            panique.to_string().replace('\n', " | ")
        ));
        defaut(panique);
    }));
    // Sonde de diagnostic : prouve que le crochet ci-dessus ecrit bien dans le journal.
    if std::env::var("TRAME_SONDE_PANIQUE").is_ok() {
        panic!("sonde : panique volontaire (TRAME_SONDE_PANIQUE)");
    }
}

fn ecrire(ligne: &str) {
    eprintln!("{ligne}");
    let Some(chemin) = LOG_PATH.get() else { return };
    let _garde = LOCK.lock();
    if DEPUIS_MESURE.fetch_add(1, Ordering::Relaxed) >= MESURE_TOUTES {
        DEPUIS_MESURE.store(0, Ordering::Relaxed);
        tourner_si_besoin(chemin);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(chemin) {
        let _ = writeln!(f, "{ligne}");
    }
}

#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => {
        $crate::log::ecrire_public(&format!("[{}] {}", $crate::log::horodatage(), format!($($arg)*)))
    };
}

#[macro_export]
macro_rules! alerte {
    ($($arg:tt)*) => {
        $crate::log::ecrire_public(&format!("[{}] !! {}", $crate::log::horodatage(), format!($($arg)*)))
    };
}

/// Point d'entree public des macros (l'implementation reste privee).
pub fn ecrire_public(ligne: &str) {
    ecrire(ligne);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_journal_trop_gros_tourne_et_un_petit_reste() {
        let dossier = std::env::temp_dir().join(format!("trame-journal-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dossier);
        let chemin = dossier.join("trame.log");
        std::fs::write(&chemin, "petit").unwrap();
        tourner_si_besoin(&chemin);
        assert!(chemin.exists(), "un petit journal reste en place");

        std::fs::write(&chemin, vec![b'x'; (TAILLE_MAX + 1) as usize]).unwrap();
        std::fs::write(dossier.join("trame.log.1"), "tres ancien").unwrap();
        tourner_si_besoin(&chemin);
        assert!(!chemin.exists(), "le gros journal est parti");
        let ancien = std::fs::metadata(dossier.join("trame.log.1")).unwrap().len();
        assert_eq!(ancien, TAILLE_MAX + 1, "il remplace l'ancien .1");
        let _ = std::fs::remove_dir_all(&dossier);
    }
}
