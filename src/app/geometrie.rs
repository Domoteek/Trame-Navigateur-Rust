//! Géométrie : place de la barre, du rail, des pages et des panneaux dans la fenêtre.
//!
//! Découpé de `app.rs` le 2026-12-12 (point 9 du plan d'amélioration) : déplacement du code
//! tel quel, seules les méthodes passent en `pub(super)` pour rester appelables d'`app.rs`.

use super::*;

impl App {
    // ---------------------------------------------------------------- geometrie

    pub fn geometrie_courante(&self) -> Geometrie {
        let taille = self.window.inner_size();
        // Style « bandeau » : la barre commence par la bande de la fenetre (28 px).
        let base = self.hauteur_titre()
            + if self.reglages.barre_extensions {
                shell::BARRE_H + shell::EXT_H
            } else {
                shell::BARRE_H
            };
        let barre = if self.panneau_ouvert { self.panneau_hauteur.max(base) } else { base };
        let echelle = self.window.scale_factor();
        let mut geo = shell::geometrie(
            taille.width,
            taille.height,
            echelle,
            self.rail_replie,
            barre,
            base,
            if self.zap_ouvert { shell::ZAP_LARGEUR } else { 0.0 },
        );
        // Menu en colonne (page, extensions, commandes) : la region ne decoupe que la colonne,
        // la page reste visible autour. Le plafond de 72 % (fait pour la Couture, pleine
        // largeur) coupait le bas du menu d'un onglet sans qu'on puisse le faire defiler
        // (retour de Clement, 2026-11-22) : ici, la barre peut aller jusqu'au bas de la fenetre.
        if self.panneau_ouvert && self.panneau_zone.is_some() {
            let voulu = (barre * echelle).round();
            let (_, _, _, h_barre) = rect_physique(geo.barre);
            if voulu > h_barre as f64 {
                let (bx, by, bl, _) = rect_physique(geo.barre);
                let h = (voulu as i32).min(taille.height as i32);
                geo.barre = wry::Rect {
                    position: tao::dpi::PhysicalPosition::new(bx, by).into(),
                    size: tao::dpi::PhysicalSize::new(bl.max(1) as u32, h.max(1) as u32).into(),
                };
            }
        }
        // Fenetre d'extension : a la taille de son contenu, accrochee sous la barre a droite
        // (Chrome l'accroche sous le bouton ; ici le bouton est a droite lui aussi).
        if let (true, Some(_), Some((l, h))) =
            (self.zap_ouvert, self.panneau_extension.as_ref(), self.popup_taille)
        {
            let (cx, cy, cl, ch) = rect_physique(geo.contenu);
            let marge = (8.0 * echelle).round() as i32;
            let l = ((l * echelle).round() as i32).clamp(1, (cl - 2 * marge).max(1));
            let h = ((h * echelle).round() as i32).clamp(1, (ch - marge).max(1));
            let x = (cx + cl - l - marge).max(cx);
            geo.zap = wry::Rect {
                position: tao::dpi::PhysicalPosition::new(x, cy).into(),
                size: tao::dpi::PhysicalSize::new(l as u32, h as u32).into(),
            };
        }
        // Choix d'un élément, volet ouvert : la page s'arrête au bord du volet, au lieu de passer
        // dessous (le volet se pose d'habitude PAR-DESSUS, pour ne pas faire bouger la page).
        if self.zap_ouvert && self.panneau_extension.is_none() && self.choix_zap.is_some() && self.choix_zap == self.actif {
            let (cx, cy, cl, ch) = rect_physique(geo.contenu);
            let (zx, _, _, _) = rect_physique(geo.zap);
            let l = (zx - cx).clamp(1, cl.max(1));
            geo.contenu = wry::Rect {
                position: tao::dpi::PhysicalPosition::new(cx, cy).into(),
                size: tao::dpi::PhysicalSize::new(l as u32, ch.max(1) as u32).into(),
            };
        }
        geo
    }

    /// Une video demande (ou quitte) le plein ecran.
    pub(super) fn sur_plein_ecran(&mut self, onglet: TabId, actif: bool) {
        if actif {
            let mode = self.reglages.plein_ecran.clone();
            // Sortie de plein écran en cours : un « plein écran » signalé maintenant est le refLET
            // de l'état d'avant (voir `plein_ecran_quitte`). Ne pas y rentrer.
            if let Some((quitte, quand)) = self.plein_ecran_quitte {
                if quitte == onglet && maintenant_ms().saturating_sub(quand) < 1_500 {
                    info!("onglet {onglet} : plein ecran ignore (on vient d'en sortir)");
                    self.plein_ecran_a_revoir = Some((onglet, quand + 1_500));
                    return;
                }
            }
            if mode == "page" || Some(onglet) != self.actif || self.plein_ecran.is_some() {
                return;
            }
            self.plein_ecran = Some(onglet);
            self.fenetre_basculee = mode == "ecran" && self.window.fullscreen().is_none();
            if self.fenetre_basculee {
                self.window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
            }
            info!("onglet {onglet} : plein ecran ({mode})");
        } else {
            if self.plein_ecran != Some(onglet) {
                return;
            }
            self.quitter_plein_ecran();
        }
        self.appliquer_geometrie();
    }

    /// Rend l'interface (fin du plein ecran, ou l'onglet n'est plus celui affiche).
    pub(super) fn quitter_plein_ecran(&mut self) {
        let Some(id) = self.plein_ecran.take() else { return };
        self.plein_ecran_quitte = Some((id, maintenant_ms()));
        // Le moteur garde SON état de plein écran (`ContainsFullScreenElement`). Sortir du plein
        // écran sans le lui dire laissait la page en affichage plein écran dans une fenêtre
        // normale : vidéo « beuguée », et fenêtre qui saute en réessayant d'y retourner (constat
        // de Clément, 2026-11-27). On lui demande donc de sortir : les deux états restent égaux.
        self.eval_sur(
            Source::Onglet(id),
            "document.fullscreenElement && document.exitFullscreen && document.exitFullscreen();",
        );
        if std::mem::take(&mut self.fenetre_basculee) {
            self.window.set_fullscreen(None);
        }
        for w in self.rail.iter().chain(self.barre.iter()) {
            let _ = w.set_visible(true);
        }
    }

    pub fn appliquer_geometrie(&mut self) {
        // Plein ecran d'une video : l'onglet couvre toute la fenetre, le reste est cache.
        if let Some(id) = self.plein_ecran {
            if Some(id) != self.actif || !self.webviews.contains_key(&id) {
                self.quitter_plein_ecran();
            } else {
                let taille = self.window.inner_size();
                let tout = wry::Rect {
                    position: tao::dpi::PhysicalPosition::new(0, 0).into(),
                    size: tao::dpi::PhysicalSize::new(taille.width.max(1), taille.height.max(1)).into(),
                };
                for w in self.rail.iter().chain(self.barre.iter()).chain(self.zap.iter()).chain(self.vue.iter()) {
                    let _ = w.set_visible(false);
                }
                for (autre, w) in self.webviews.iter() {
                    if *autre == id {
                        let _ = w.set_bounds(tout);
                        let _ = w.set_visible(true);
                        crate::fenetres::au_premier_plan(w);
                    } else {
                        let _ = w.set_visible(false);
                    }
                }
                return;
            }
        }
        let geo = self.geometrie_courante();
        if let Some(w) = &self.rail {
            let _ = w.set_bounds(geo.rail);
        }
        if let Some(w) = &self.barre {
            let _ = w.set_bounds(geo.barre);
        }
        if let Some(w) = &self.vue {
            let _ = w.set_bounds(geo.contenu);
        }
        if let Some(w) = &self.zap {
            let _ = w.set_bounds(geo.zap);
            let _ = w.set_visible(self.zap_ouvert);
        }
        let actif = self.actif;
        let vue = self.vue_trame;
        let cote = self.rects_cote(&geo);
        for (id, w) in self.webviews.iter() {
            match cote {
                Some((g, d, gauche, droite, _)) if *id == g || *id == d => {
                    let _ = w.set_bounds(if *id == g { gauche } else { droite });
                    crate::moteur_ext::regler_visible(w, true);
                }
                _ => {
                    let _ = w.set_bounds(geo.contenu);
                    crate::moteur_ext::regler_visible(w, Some(*id) == actif && !vue);
                }
            }
        }
        self.superposer(&geo);
    }

    /// Le menu des extensions, la Couture et la fenetre d'extension se posent PAR-DESSUS la
    /// page : toutes les webviews se clippent entre soeurs, le panneau de droite puis la barre
    /// passent au premier plan, et la barre agrandie est decoupee a la ligne du haut plus la
    /// colonne du menu (coins arrondis). Voir `fenetres.rs`.
    pub(super) fn superposer(&self, geo: &Geometrie) {
        let toutes = self
            .webviews
            .values()
            .chain(self.vue.iter())
            .chain(self.zap.iter())
            .chain(self.barre.iter())
            .chain(self.rail.iter());
        for w in toutes {
            crate::fenetres::clip_soeurs(w);
        }
        let echelle = self.window.scale_factor();
        let reduite = self.window.is_minimized();
        // Coup d'oeil : au-dessus de la page, sous la fenetre d'extension et la barre ; coins
        // arrondis (region) et ombre.
        match (&self.apercu, &self.ombre_apercu) {
            (Some(w), ombre) if !reduite => {
                let (cx, cy, cl, ch) = rect_physique(geo.contenu);
                let (l, h) = (((cl as f64) * 0.84) as i32, ((ch as f64) * 0.88) as i32);
                let (x, y) = (cx + (cl - l) / 2, cy + (ch - h) / 2);
                let _ = w.set_bounds(wry::Rect {
                    position: tao::dpi::PhysicalPosition::new(x, y).into(),
                    size: tao::dpi::PhysicalSize::new(l.max(1) as u32, h.max(1) as u32).into(),
                });
                crate::fenetres::clip_soeurs(w);
                crate::fenetres::au_premier_plan(w);
                let rayon = (14.0 * echelle).round() as i32;
                crate::fenetres::region(w, Some((&[], &[(0, 0, l, h)], rayon)));
                if let Some(o) = ombre {
                    o.montrer(crate::ombre::Forme { x, y, largeur: l, hauteur: h, rayon }, echelle);
                }
            }
            (_, Some(o)) => o.cacher(),
            _ => {}
        }
        if self.zap_ouvert {
            if let Some(w) = &self.zap {
                crate::fenetres::au_premier_plan(w);
            }
        }
        // Ombre de la fenetre d'extension (pas du panneau du zappeur, colle au bord).
        if let Some(o) = &self.ombre_popup {
            if self.zap_ouvert && self.panneau_extension.is_some() && !reduite {
                let (x, y, l, h) = rect_physique(geo.zap);
                o.montrer(crate::ombre::Forme { x, y, largeur: l, hauteur: h, rayon: 0 }, echelle);
            } else {
                o.cacher();
            }
        }
        let Some(barre) = &self.barre else { return };
        crate::fenetres::au_premier_plan(barre);
        if !self.panneau_ouvert || reduite {
            crate::fenetres::region(barre, None);
            if let Some(o) = &self.ombre_menu {
                o.cacher();
            }
            return;
        }
        let (bx, by, bl, bh) = rect_physique(geo.barre);
        let (_, cy, _, _) = rect_physique(geo.contenu);
        let base = (cy - by).max(1);
        let ligne = [(0, 0, bl, base)];
        let dessous = (bh - base).max(1);
        match self.panneau_zone {
            Some((x, l, haut)) => {
                // Meme precaution que dans `shell::geometrie` : sur une fenetre minuscule, les
                // bornes hautes de ces `clamp` tombent sous leurs bornes basses (mesure du
                // 2026-11-22, fenetre reduite).
                let x = ((x * echelle).round() as i32).clamp(0, (bl - 1).max(0));
                let l = ((l * echelle).round() as i32).clamp(1, (bl - x).max(1));
                let rayon = (12.0 * echelle).round() as i32;
                let haut = (haut * echelle).round() as i32;
                // Menu pose plus bas (clic droit sur un onglet) : une carte detachee, quatre
                // coins arrondis. Sinon la colonne remonte sous la ligne du haut pour que ses
                // coins hauts arrondis n'y creusent pas d'encoche : seuls les bas se voient.
                let (colonne, ombre_y) = if haut > base && haut < bh - 1 {
                    ((x, haut, l, bh - haut), haut)
                } else {
                    ((x, base - rayon, l, dessous + rayon), base)
                };
                crate::fenetres::region(barre, Some((&ligne, &[colonne], rayon)));
                if let Some(o) = &self.ombre_menu {
                    o.montrer(
                        crate::ombre::Forme { x: bx + x, y: by + ombre_y, largeur: l, hauteur: bh - ombre_y, rayon },
                        echelle,
                    );
                }
            }
            None => {
                let tout = [(0, base, bl, dessous)];
                crate::fenetres::region(barre, Some((&ligne, &tout, 0)));
                if let Some(o) = &self.ombre_menu {
                    o.montrer(
                        crate::ombre::Forme { x: bx, y: by + base, largeur: bl, hauteur: dessous, rayon: 0 },
                        echelle,
                    );
                }
            }
        }
        let _ = bx;
    }

    /// La fenetre a bouge : les ombres (fenetres a part) la suivent.
    pub fn deplacee(&mut self) {
        let geo = self.geometrie_courante();
        self.superposer(&geo);
    }

    pub fn redimensionner(&mut self) {
        // Fenetre reduite dans la barre des taches : Windows ne lui laisse qu'une taille
        // symbolique. Rien a disposer tant qu'elle est la, et sa geometrie ne veut plus rien
        // dire ; la restauration renvoie un `Resized` avec la vraie taille.
        if self.window.is_minimized() {
            return;
        }
        let taille = self.window.inner_size();
        self.derniere_taille = (taille.width, taille.height);
        self.appliquer_geometrie();
        self.suivre_agrandissement();
        self.pousser_etat();
    }

    /// La fenetre vient de reprendre le focus (alt-tab, clic sur la barre de titre) : on le
    /// redonne a la webview active, sinon les raccourcis clavier ne partent plus vers la page
    /// tant que l'utilisateur n'a pas reclique dedans.
    pub fn refocaliser(&mut self) {
        // De retour des Parametres de Windows ? L'etat « navigateur par defaut » a pu changer.
        if self.par_defaut.is_some() {
            self.verifier_par_defaut();
        }
        if self.vue_trame {
            if let Some(vue) = &self.vue {
                let _ = vue.focus();
            }
            return;
        }
        if let Some(id) = self.actif {
            if let Some(w) = self.webviews.get(&id) {
                let _ = w.focus();
            }
        }
    }
}
