//! Mini-lecteur : une petite fenêtre qui remplace la fenêtre principale.

use slint::{CloseRequestResponse, ComponentHandle, Image};

use super::wiring::wire_lyrics;
use super::{with_app, App, APP};
use crate::{AppState, LyricsState, MiniWindow};

impl App {
    pub(super) fn open_mini(&mut self) {
        if self.mini.is_some() {
            return;
        }
        let (Some(main), Ok(mini)) = (self.win.upgrade(), MiniWindow::new()) else { return };
        let Some(app) = APP.with(|a| a.borrow().clone()) else { return };
        let state = mini.global::<LyricsState>();
        wire_lyrics(&state, &app);
        self.lyr_push_state(&state);
        let now = main.global::<AppState>();
        mini.set_art(now.get_np_cover());
        mini.set_has_art(now.get_np_has_cover());
        mini.on_restore(|| with_app(|a| a.close_mini()));
        mini.on_quit(|| {
            let _ = slint::quit_event_loop();
        });
        mini.window().on_close_requested(|| {
            with_app(|a| a.close_mini());
            CloseRequestResponse::KeepWindowShown
        });
        // La mini-fenêtre d'abord : sans fenêtre visible, l'application se fermerait.
        if mini.show().is_err() {
            return;
        }
        crate::icon::apply_when_ready(mini.as_weak(), 50);
        self.mini = Some(mini);
        self.apply_accent();
        let _ = main.hide();
    }

    /// Revient à la fenêtre principale.
    pub(super) fn close_mini(&mut self) {
        let (Some(mini), Some(main)) = (self.mini.take(), self.win.upgrade()) else { return };
        let _ = main.show();
        let _ = mini.hide();
        // on peut être dans un callback de la mini-fenêtre : sa destruction est différée
        slint::Timer::single_shot(Default::default(), move || drop(mini));
    }

    pub(super) fn mini_set_cover(&self, cover: Option<Image>) {
        if let Some(mini) = &self.mini {
            mini.set_has_art(cover.is_some());
            mini.set_art(cover.unwrap_or_default());
        }
    }
}
