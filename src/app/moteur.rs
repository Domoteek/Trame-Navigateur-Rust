//! Vie et mort du moteur : detruire la page d'un onglet, et relancer Trame quand WebView2 tombe.
//! Le pourquoi et les regles sont dans `moteur_perdu.rs`.

use super::*;
use crate::moteur_perdu::{self, Relance};

impl App {
    /// Detruit la page d'un onglet. Vrai si elle existait.
    ///
    /// Une page en pause est reprise d'abord : les deux plantages connus du moteur ont suivi la
    /// destruction d'une page en pause (lien probable, non prouve : ~300 autres se sont bien
    /// passees).
    pub(super) fn detruire_webview(&mut self, id: TabId) -> bool {
        let Some(w) = self.webviews.remove(&id) else { return false };
        let en_pause = self.en_pause.remove(&id);
        // Demande encore sans reponse : la pause peut etre en train de prendre.
        if self.pause_demandee.remove(&id) | en_pause {
            crate::moteur_ext::reprendre(&w);
            if en_pause {
                info!("onglet {id} : sorti de pause avant destruction");
            }
        }
        true
    }

    pub fn moteur_est_perdu(&self) -> bool {
        self.moteur_perdu.is_some()
    }

    pub fn agrandir(&self) {
        self.window.set_maximized(true);
    }

    pub fn reduire_sans_activer(&self) {
        use tao::platform::windows::WindowExtWindows;
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMINNOACTIVE};
        let hwnd = windows::Win32::Foundation::HWND(self.window.hwnd() as *mut core::ffi::c_void);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
        }
    }

    /// Le moteur vient de tomber. Chaque surface le signale : seul le premier message compte.
    pub(super) fn sur_moteur_arrete(&mut self, code: i32) {
        if self.moteur_perdu.is_some() || self.quitter {
            return;
        }
        self.moteur_perdu = Some(maintenant_ms());
        alerte!("moteur WebView2 arrete (code {code:#x}) : session ecrite, relance de Trame");
        // Tombe avant la restauration : la session du disque est la bonne, ne pas y toucher.
        if self.restaure {
            self.sauver();
        }
    }

    /// Une fois le delai de grace passe : relance, ou renonce si le moteur retombe sans cesse.
    pub(super) fn relancer_apres_moteur(&mut self, now: u64) {
        let Some(depuis) = self.moteur_perdu else { return };
        if self.quitter || self.moteur_abandonne || now.saturating_sub(depuis) < moteur_perdu::GRACE_MS {
            return;
        }
        if moteur_perdu::windows_s_arrete() {
            info!("moteur arrete pendant l'arret de Windows : pas de relance");
            self.quitter = true;
            return;
        }
        let tenu = depuis.saturating_sub(self.demarrage_ms);
        let de_suite = moteur_perdu::relance().map(|r| r.de_suite).unwrap_or(0);
        let Some(rang) = moteur_perdu::prochaine(tenu, de_suite) else {
            alerte!("moteur arrete {} fois de suite au demarrage : Trame renonce", de_suite + 1);
            self.renoncer_au_moteur();
            return;
        };
        let consigne = Relance {
            de_suite: rang,
            fond: !self.au_premier_plan(),
            agrandie: self.window.is_maximized(),
            reduite: self.window.is_minimized(),
        };
        match crate::chien_de_garde::preparer_relance_avec(&[(moteur_perdu::VAR, consigne.ecrire())]) {
            Ok(()) => {
                info!("moteur arrete : nouveau Trame lance (relance {rang}, {consigne:?})");
                self.quitter = true;
            }
            Err(e) => {
                alerte!("moteur arrete : relance impossible ({e})");
                self.renoncer_au_moteur();
            }
        }
    }

    /// La boite de Windows attend un clic : hors de la boucle, sinon le chien de garde la
    /// prendrait pour un blocage et relancerait Trame.
    fn renoncer_au_moteur(&mut self) {
        self.moteur_abandonne = true;
        if std::env::var_os("TRAME_CACHEE").is_some() {
            self.quitter = true;
            return;
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            moteur_perdu::dire_le_renoncement();
            let _ = proxy.send_event(UserEvent::MoteurAbandon);
        });
    }
}
