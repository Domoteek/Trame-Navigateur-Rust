//! Historique : ce qui y entre, et la page « Historique » (Ctrl+H, `ui/historique.html`).

use super::*;

/// Une page rechargee ou reveillee dans ce delai n'est pas une nouvelle visite.
const MEME_VISITE_MS: u64 = 30 * 60_000;
/// Le vrai titre arrive parfois apres la fin du chargement : on corrige la visite jusque-la.
const TITRE_TARDIF_MS: u64 = 30_000;

impl App {
    /// Note une visite. Uniquement du web reel, et jamais depuis une navigation privee.
    ///
    /// Appelee a la fin d'un chargement, et quand l'adresse change sans rechargement (video
    /// suivante de YouTube) : les deux peuvent dire la meme visite, une seule est gardee.
    pub(super) fn noter_visite(&mut self, id: TabId, url: &str) {
        if !url.starts_with("http") || self.onglet_prive(id) {
            return;
        }
        let ts = maintenant_ms();
        let deja = self
            .derniere_visite
            .get(&id)
            .is_some_and(|(vue, quand)| vue == url && ts.saturating_sub(*quand) < MEME_VISITE_MS);
        if deja {
            return;
        }
        self.derniere_visite.insert(id, (url.to_string(), ts));
        let titre = self.trouver(id).map(|o| o.libelle()).unwrap_or_default();
        let entree = EntreeHistorique { url: url.to_string(), titre, ts };
        self.profil.ajouter_historique(&entree);
        self.historique.push(entree);
        if self.historique.len() > 5000 {
            self.historique.remove(0);
        }
    }

    /// Le titre d'un onglet vient de changer : la visite notee a l'instant portait peut-etre
    /// encore celui de la page d'avant. La ligne corrigee est ajoutee au fichier avec la meme
    /// date ; a la relecture, la derniere l'emporte (`Profil::charger_historique`).
    pub(super) fn corriger_titre_visite(&mut self, id: TabId) {
        let Some((url, ts)) = self.derniere_visite.get(&id).cloned() else { return };
        if maintenant_ms().saturating_sub(ts) > TITRE_TARDIF_MS {
            return;
        }
        let Some(titre) = self.trouver(id).filter(|o| o.url == url).map(|o| o.libelle()) else { return };
        let Some(e) = self.historique.iter_mut().rev().find(|e| e.ts == ts && e.url == url) else { return };
        if e.titre != titre {
            e.titre = titre;
            let corrigee = e.clone();
            self.profil.ajouter_historique(&corrigee);
        }
    }

    /// Envoie tout l'historique a la page qui le demande, du plus recent au plus ancien. A part
    /// de l'etat, qui part a chaque changement : 5 000 lignes n'ont rien a y faire.
    pub(super) fn envoyer_historique(&self, source: Source) {
        let lignes: Vec<Value> = self
            .historique
            .iter()
            .rev()
            .map(|e| json!([e.ts, e.url, e.titre]))
            .collect();
        // La page a pu changer entre la demande et la reponse : jamais vers un site.
        self.eval_sur(
            source,
            &format!(
                "if (location.hostname === \"trame.localhost\" && window.trame && window.trame.historique) window.trame.historique({});",
                Value::Array(lignes)
            ),
        );
    }

    /// Ouvre une visite dans un nouvel onglet : la page Historique reste ouverte.
    pub(super) fn ouvrir_visite(&mut self, url: &str, fond: bool) {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        let id = self.ouvrir_onglet_mode(url.to_string(), Declencheur::NouvelOnglet, None, None, !fond);
        if !fond {
            self.activer(id);
        }
        self.pousser_etat();
    }

    /// Retire des visites, designees par leur date.
    pub(super) fn oublier_visites(&mut self, dates: &std::collections::HashSet<u64>) {
        let avant = self.historique.len();
        self.historique.retain(|e| !dates.contains(&e.ts));
        let retirees = avant - self.historique.len();
        if retirees > 0 {
            self.profil.reecrire_historique(&self.historique);
            info!("historique : {retirees} visite(s) oubliee(s)");
            self.pousser_etat();
        }
    }
}
