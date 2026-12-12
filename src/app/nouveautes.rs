//! Nouveautés : la page `trame://localhost/nouveautes.html`, la carte « Trame est à jour » au
//! premier démarrage d'une version, et le résumé de la proposition de mise à jour.
//!
//! Demande de Clément du 2026-12-07 (« les trois », puis « 1, 4 et 6 » sur
//! `docs/maquettes/nouveautes.html`) : un journal des changements tiré des releases GitHub,
//! puisque chaque version y est publiée avec ses notes. Lecture et copie : `src/nouveautes.rs`.
//!
//! Les notes ne voyagent PAS dans l'état poussé à chaque image (plusieurs dizaines de Ko) : la
//! page les demande (`{ m: "nouveautes" }`) et Trame les lui renvoie, puis les repousse quand une
//! lecture fraîche arrive.

use super::*;

/// Une copie plus vieille que ça est relue sur GitHub quand la page s'ouvre.
const RELIRE_APRES_MS: u64 = 10 * 60 * 1000;
/// La carte d'après mise à jour attend au plus ça les notes fraîches, puis se pose sans elles.
const ATTENTE_NOTES_MS: u64 = 20_000;
/// Au-delà, plus de carte : on ne l'impose pas une demi-heure après le démarrage.
const ANNONCE_MAX_MS: u64 = 120_000;

/// Carte « Trame est à jour » (variante 4 de la maquette) : en bas à droite de l'onglet affiché,
/// au même endroit et du même style que la proposition de mise à jour. Une seule fois par version.
const CARTE_A_JOUR: &str = r#"(function () {
  var T = __TRAME_TEINTE__;
  var J = '__TRAME_JETON__';
  var D = __DONNEES__;
  var id = 'trame-carte-a-jour';
  var ancien = document.getElementById(id);
  if (ancien) ancien.remove();
  var boite = document.createElement('div');
  boite.id = id;
  boite.setAttribute('style', 'position:fixed;z-index:2147483646;right:22px;bottom:22px;width:350px;padding:16px 18px;border-radius:14px;background:' + T.surface + ';color:' + T.texte + ';font:14px system-ui;box-shadow:0 18px 50px rgba(0,0,0,.6);border:1px solid rgba(' + T.rgb + ',.35)');
  var titre = document.createElement('div');
  titre.textContent = 'Trame est à jour : ' + D.version;
  titre.setAttribute('style', 'font-weight:600;font-size:14px;margin-bottom:5px;line-height:1.3');
  var detail = document.createElement('div');
  detail.textContent = D.titre || 'Voir ce qui a changé dans cette version.';
  detail.setAttribute('style', 'font-size:12.5px;color:#9fb0c9;margin-bottom:12px;line-height:1.45');
  var rangee = document.createElement('div');
  rangee.setAttribute('style', 'display:flex;gap:10px;justify-content:flex-end');
  function bouton(texte, fond, encre, message) {
    var b = document.createElement('button');
    b.textContent = texte;
    b.setAttribute('style', 'padding:8px 15px;border-radius:9px;border:1px solid rgba(255,255,255,.18);background:' + fond + ';color:' + encre + ';font-size:13px;font-weight:600;cursor:pointer');
    b.addEventListener('click', function (e) {
      if (!e.isTrusted) return;
      boite.remove();
      if (message) { try { window.__trame_signe(message, J); } catch (err) {} }
    });
    rangee.appendChild(b);
  }
  bouton('Fermer', T.surface2, T.texte, null);
  bouton('Voir les nouveautés', T.accent, '#0b0f17', 'nouveautesVoir');
  boite.appendChild(titre);
  boite.appendChild(detail);
  boite.appendChild(rangee);
  (document.body || document.documentElement).appendChild(boite);
})();"#;

/// JSON sûr à coller dans un script : `</` coupé (jamais de fin de balise).
fn json_pour_script(valeur: &Value) -> String {
    valeur.to_string().replace("</", "<\\/")
}

impl App {
    /// Messages de la page Nouveautés, et « Voir les nouveautés » des cartes posées dans les pages.
    pub(super) fn traiter_ipc_nouveautes(&mut self, source: Source, m: &str) -> bool {
        match m {
            "nouveautes" => {
                self.envoyer_nouveautes(Some(source));
                let vieille = maintenant_ms().saturating_sub(self.nouveautes.lu_ms) > RELIRE_APRES_MS;
                if vieille {
                    self.relire_nouveautes();
                }
                true
            }
            "nouveautesRelire" => {
                self.relire_nouveautes();
                true
            }
            "nouveautesVoir" => {
                self.ouvrir_page_interne(PAGE_NOUVEAUTES);
                true
            }
            _ => false,
        }
    }

    /// Lecture sur GitHub en fil annexe (une seule à la fois).
    fn relire_nouveautes(&mut self) {
        if self.nouveautes_en_cours {
            return;
        }
        self.nouveautes_en_cours = true;
        self.envoyer_nouveautes(None);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::Nouveautes(crate::nouveautes::telecharger()));
        });
    }

    /// GitHub a répondu (ou pas) : copie du profil mise à jour, pages ouvertes rafraîchies.
    pub(super) fn nouveautes_lues(&mut self, versions: Option<Vec<crate::nouveautes::Version>>) {
        self.nouveautes_en_cours = false;
        match versions {
            Some(versions) => {
                self.nouveautes = crate::nouveautes::Copie { lu_ms: maintenant_ms(), versions };
                crate::nouveautes::sauver(&self.profil.racine().join("nouveautes.json"), &self.nouveautes);
            }
            None => info!("nouveautes : GitHub injoignable, la copie du profil reste ({} version(s))", self.nouveautes.versions.len()),
        }
        self.envoyer_nouveautes(None);
    }

    /// Envoie les notes à une page (celle qui les demande) ou à toutes les pages Nouveautés ouvertes.
    fn envoyer_nouveautes(&self, cible: Option<Source>) {
        let donnees = json!({
            "installee": crate::maj::ACTUELLE,
            "disponible": self.maj.as_ref().map(|m| m.version.clone()),
            "luMs": self.nouveautes.lu_ms,
            "enCours": self.nouveautes_en_cours,
            "versions": self.nouveautes.versions,
        });
        let js = format!("window.trame && window.trame.nouveautes && window.trame.nouveautes({})", json_pour_script(&donnees));
        match cible {
            Some(source) => self.eval_sur(source, &js),
            None => {
                for o in self.session.onglets.iter().filter(|o| o.url == PAGE_NOUVEAUTES) {
                    if let Some(w) = self.webviews.get(&o.id) {
                        let _ = w.evaluate_script(&js);
                    }
                }
            }
        }
    }

    /// Ce que la mise à jour vers `disponible` apporte : (numéro, titre), plus récente d'abord.
    pub(super) fn resume_maj(&self, disponible: &str) -> Vec<(String, String)> {
        crate::nouveautes::entre(&self.nouveautes.versions, crate::maj::ACTUELLE, disponible)
            .into_iter()
            .map(|v| (v.version.clone(), v.titre.clone()))
            .collect()
    }

    /// Au battement : pose la carte « Trame est à jour » une fois l'interface prête, de
    /// préférence avec le titre frais de la version (les notes sont lues au démarrage).
    pub(super) fn annoncer_version(&mut self, now: u64) {
        let Some(version) = self.annonce_version.clone() else { return };
        let ecoule = now.saturating_sub(self.demarrage_ms);
        if ecoule < 5_000 || (self.nouveautes_en_cours && ecoule < ATTENTE_NOTES_MS) {
            return;
        }
        if ecoule > ANNONCE_MAX_MS {
            info!("nouveautes : carte de la {version} abandonnee (aucun onglet affiche a temps)");
            self.annonce_version = None;
            return;
        }
        let Some(actif) = self.actif else { return };
        if !self.webviews.contains_key(&actif) {
            return;
        }
        self.annonce_version = None;
        let titre = self.nouveautes.versions.iter().find(|v| v.version == version).map(|v| v.titre.clone());
        let donnees = json!({ "version": version, "titre": titre });
        let js = crate::jeton::poser(&crate::teinte::injecter(CARTE_A_JOUR, &self.palette()))
            .replace("__DONNEES__", &json_pour_script(&donnees));
        info!("nouveautes : carte « Trame est a jour » ({version}) posee dans l'onglet {actif}");
        self.eval_sur(Source::Onglet(actif), &js);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_carte_suit_la_teinte_et_porte_le_jeton() {
        let ambre = crate::teinte::palette("ambre", None);
        let js = crate::jeton::poser(&crate::teinte::injecter(CARTE_A_JOUR, &ambre))
            .replace("__DONNEES__", &json_pour_script(&json!({ "version": "0.4.117", "titre": "a </script> b" })));
        assert!(!js.contains("__TRAME_TEINTE__") && !js.contains("__TRAME_JETON__") && !js.contains("__DONNEES__"));
        assert!(js.contains("nouveautesVoir"));
        assert!(js.contains(r#"a <\/script> b"#), "un titre ne ferme jamais la balise");
        assert!(js.trim_end().ends_with("})();"));
    }
}
