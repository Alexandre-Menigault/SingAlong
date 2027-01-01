//! Icône des fenêtres (barre de titre, barre des tâches).
//!
//! Posée directement sur la fenêtre winit : la propriété `icon` de Slint n'est pas appliquée
//! pour les images intégrées au binaire.

use std::time::Duration;

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::ComponentHandle;

const ICON_PNG: &[u8] = include_bytes!("../ui/icons/app.png");

fn apply(window: &slint::Window) {
    let Some(t) = singalong_core::covers::decode_rgba(ICON_PNG) else { return };
    let Ok(icon) = winit::window::Icon::from_rgba(t.rgba, t.width, t.height) else { return };
    window.with_winit_window(|w| w.set_window_icon(Some(icon)));
}

/// La fenêtre winit n'existe qu'une fois la boucle d'événements démarrée : on réessaie
/// brièvement (toutes les 100 ms, 5 s au plus) jusqu'à ce qu'elle soit prête.
pub fn apply_when_ready<W: ComponentHandle + 'static>(weak: slint::Weak<W>, attempts: u32) {
    let Some(w) = weak.upgrade() else { return };
    if w.window().has_winit_window() {
        apply(w.window());
    } else if attempts > 0 {
        slint::Timer::single_shot(Duration::from_millis(100), move || apply_when_ready(weak, attempts - 1));
    }
}
