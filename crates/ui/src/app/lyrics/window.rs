//! Paroles : fenêtre détachée.

use singalong_core::i18n::trf;
use slint::CloseRequestResponse;
use slint::ComponentHandle;

use super::idle::IdleWatch;
use crate::app::wiring::wire_lyrics;
use crate::app::with_app;
use crate::app::App;
use crate::app::APP;
use crate::{LyricsState, LyricsWindow};

impl App {
    pub(in crate::app) fn lyrics_window(&self) -> Option<&LyricsWindow> {
        self.lyr.window.as_ref()
    }

    pub(in crate::app) fn lyr_detach(&mut self) {
        if self.lyr.window.is_some() {
            return;
        }
        let window = match LyricsWindow::new() {
            Ok(w) => w,
            Err(e) => {
                self.status(trf("Could not open the lyrics window: {e}", &[("e", &e.to_string())]));
                return;
            }
        };
        self.lyr.window = Some(window);
        let Some(window) = self.lyr.window.as_ref() else { return };
        let state = window.global::<LyricsState>();
        self.lyr.attach_models(&state);
        self.lyr_push_state(&state);
        if let Some(app) = APP.with(|a| a.borrow().clone()) {
            wire_lyrics(&state, &app);
            window.window().on_close_requested(move || {
                app.borrow_mut().lyr_attach();
                CloseRequestResponse::HideWindow
            });
        }
        if let Err(e) = window.show() {
            self.status(trf("Could not show the lyrics window: {e}", &[("e", &e.to_string())]));
            self.lyr.window = None;
            return;
        }
        crate::icon::apply_when_ready(window.as_weak(), 50);
        self.lyr.idle = Some(IdleWatch::install(window));
        self.apply_accent();
        self.lyr_apply(|s| s.set_detached(true));
    }

    /// Ferme la fenêtre détachée (la suppression est différée : on peut être dans un de ses callbacks).
    pub(in crate::app) fn lyr_attach(&mut self) {
        self.lyr.fullscreen = false;
        self.lyr.idle = None;
        self.lyr_apply(|s| {
            s.set_detached(false);
            s.set_fullscreen(false);
        });
        with_app(|app| {
            if let Some(w) = app.lyr.window.take() {
                let _ = w.hide();
            }
        });
    }

    /// Ferme la fenêtre détachée (fermeture de la fenêtre principale).
    pub(in crate::app) fn lyr_close_window(&mut self) {
        self.lyr.idle = None;
        if let Some(w) = self.lyr.window.take() {
            let _ = w.hide();
        }
    }

    pub(in crate::app) fn lyr_toggle_fullscreen(&mut self) {
        self.lyr.fullscreen = !self.lyr.fullscreen;
        let on = self.lyr.fullscreen;
        self.lyr_apply(|s| s.set_fullscreen(on));
        // Le délai repart de la bascule (F11 sans toucher la souris compris).
        if let Some(idle) = &self.lyr.idle {
            idle.wake();
        }
    }
}
