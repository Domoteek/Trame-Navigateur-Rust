//! Le moteur WebView2 s'est arrete : Trame redemarre au lieu de rester une fenetre morte.
//!
//! Le 2026-12-23 et le 2026-12-27, le processus principal de WebView2 (159.0.4402.78) a plante
//! une seconde apres la mise en veille d'un onglet : acces memoire invalide dans
//! `aura::WindowTreeHost::DestroyCompositor`, donc dans le code de Microsoft. Toutes les pages
//! disparaissent d'un coup, interface comprise, mais trame.exe vit encore : ni le journal ni le
//! chien de garde (qui ne voit que les blocages de la boucle) ne disaient quoi que ce soit.
//!
//! Le moteur previent chaque surface (`ProcessFailed`, voir `moteur_ext::surveiller_moteur`).
//! Trame ecrit la session, attend `GRACE_MS`, puis passe la main a un nouveau Trame.

use std::sync::OnceLock;

/// Delai avant la relance : a l'arret de Windows, le moteur peut tomber juste avant Trame. Si
/// Trame est arrete lui aussi, il ne doit pas en lancer un autre entre-temps.
pub const GRACE_MS: u64 = 1_500;
/// Un moteur qui a tenu ce temps n'est pas « en panne au demarrage » : le compte repart de zero.
const TENU_MS: u64 = 60_000;
/// Relances rapprochees permises. Le mode sans echec (deux demarrages interrompus) a ainsi le
/// temps de couper les extensions Chrome avant que Trame ne renonce.
const RELANCES_MAX: u32 = 3;
/// Ce que l'ancien Trame dit au nouveau : `relances de suite,fond,agrandie,reduite`.
pub const VAR: &str = "TRAME_RELANCE_MOTEUR";

/// Comment ce Trame a ete relance apres un arret du moteur.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Relance {
    pub de_suite: u32,
    /// L'ancienne fenetre n'etait pas au premier plan (un jeu, une autre appli) : la nouvelle ne
    /// doit pas prendre le focus.
    pub fond: bool,
    pub agrandie: bool,
    pub reduite: bool,
}

impl Relance {
    pub fn ecrire(&self) -> String {
        format!("{},{},{},{}", self.de_suite, self.fond as u8, self.agrandie as u8, self.reduite as u8)
    }

    fn lire(texte: &str) -> Option<Self> {
        let v: Vec<u32> = texte.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        let [de_suite, fond, agrandie, reduite] = v[..] else { return None };
        Some(Relance { de_suite, fond: fond != 0, agrandie: agrandie != 0, reduite: reduite != 0 })
    }
}

static RECUE: OnceLock<Option<Relance>> = OnceLock::new();

/// Au tout debut du demarrage : lit la consigne, et la retire pour que les programmes lances par
/// Trame n'en heritent pas.
pub fn au_demarrage() {
    let lue = std::env::var(VAR).ok().and_then(|t| Relance::lire(&t));
    std::env::remove_var(VAR);
    let _ = RECUE.set(lue);
}

/// La consigne recue, si ce Trame remplace un Trame dont le moteur s'est arrete.
pub fn relance() -> Option<Relance> {
    RECUE.get().copied().flatten()
}

/// Rang de la prochaine relance, ou `None` s'il faut renoncer (le moteur retombe a chaque fois).
pub fn prochaine(tenu_ms: u64, de_suite: u32) -> Option<u32> {
    if tenu_ms >= TENU_MS {
        Some(1)
    } else if de_suite >= RELANCES_MAX {
        None
    } else {
        Some(de_suite + 1)
    }
}

/// Windows est-il en train de s'arreter ? Rien a relancer dans ce cas.
pub fn windows_s_arrete() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

/// Renoncement : l'interface n'existe plus, seule une boite de Windows peut encore le dire.
/// **Bloque** le fil appelant.
pub fn dire_le_renoncement() {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND};
    unsafe {
        MessageBoxW(
            None,
            w!("Le moteur d'affichage (WebView2) s'arrête à chaque démarrage. Trame a essayé plusieurs fois et va se fermer.\n\nTes onglets sont enregistrés. Redémarre l'ordinateur, ou relance Trame en gardant la touche Maj enfoncée pour couper les extensions."),
            w!("Trame"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_consigne_fait_l_aller_retour() {
        let r = Relance { de_suite: 2, fond: true, agrandie: false, reduite: true };
        assert_eq!(Relance::lire(&r.ecrire()), Some(r));
        assert_eq!(Relance::lire(""), None);
        assert_eq!(Relance::lire("1,0"), None);
        assert_eq!(Relance::lire("x,0,0,0"), None);
    }

    #[test]
    fn un_moteur_qui_retombe_aussitot_finit_par_un_renoncement() {
        assert_eq!(prochaine(2_000, 0), Some(1));
        assert_eq!(prochaine(2_000, 1), Some(2));
        assert_eq!(prochaine(2_000, 2), Some(3));
        assert_eq!(prochaine(2_000, 3), None);
        // Il a tenu : c'est un nouveau plantage, pas la suite du precedent.
        assert_eq!(prochaine(60_000, 3), Some(1));
    }
}
