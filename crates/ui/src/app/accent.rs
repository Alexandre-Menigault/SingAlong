//! Accent de l'interface, tiré de la pochette en cours, dans toutes les fenêtres.

use slint::{Color, ComponentHandle};

use super::App;
use crate::Theme;

impl App {
    /// Applique la couleur courante (ou le violet d'origine) à toutes les fenêtres ouvertes.
    pub(super) fn apply_accent(&self) {
        let accent = self.accent;
        let rgb = |c: [u8; 3]| Color::from_rgb_u8(c[0], c[1], c[2]);
        let set = |t: Theme<'_>| {
            t.set_tinted(accent.is_some());
            if let Some(a) = accent {
                t.set_tint(rgb(a.base));
                t.set_tint_text(rgb(a.text));
            }
        };
        if let Some(w) = self.win.upgrade() {
            set(w.global::<Theme>());
        }
        if let Some(w) = self.lyrics_window() {
            set(w.global::<Theme>());
        }
        if let Some(w) = &self.mini {
            set(w.global::<Theme>());
        }
    }
}
