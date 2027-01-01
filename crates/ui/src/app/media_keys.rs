//! Touches média et intégration du bureau (MPRIS).

use singalong_core::player::Command;
use singalong_core::player::PlaybackState;
use slint::ComponentHandle;

use slint::winit_030::winit::window::UserAttentionType;
use slint::winit_030::WinitWindowAccessor;

use super::App;
use crate::activation;
use crate::mpris;
use crate::mpris::MediaCmd;

impl App {
    pub(super) fn mpris_send(&self, u: mpris::Update) {
        if let Some(m) = &self.mpris {
            m.send(u);
        }
    }

    pub(super) fn media_cmd(&mut self, cmd: MediaCmd) {
        match cmd {
            MediaCmd::Play => {
                if self.state != PlaybackState::Playing {
                    self.toggle_play();
                }
            }
            MediaCmd::Pause => {
                if self.state == PlaybackState::Playing {
                    self.send(Command::Pause);
                }
            }
            MediaCmd::PlayPause => self.toggle_play(),
            MediaCmd::Stop => self.send(Command::Stop),
            MediaCmd::Next => self.next(),
            MediaCmd::Previous => self.previous(),
            MediaCmd::SeekRelative(us) => {
                let target = (self.lyr_pos_ms() as i64 + us / 1000).max(0) as u64;
                self.seek_to_ms(target);
            }
            MediaCmd::SetPosition(us) => self.seek_to_ms((us / 1000).max(0) as u64),
            MediaCmd::SetVolume(v) => self.volume_released(v.clamp(0.0, 1.0) as f32),
            MediaCmd::SetShuffle(on) => {
                if on != self.prefs.shuffle {
                    self.toggle_shuffle();
                }
            }
            MediaCmd::SetRepeat(r) => {
                while self.prefs.repeat != r {
                    self.cycle_repeat();
                }
            }
            MediaCmd::Raise => self.raise_window(None),
            MediaCmd::Quit => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    /// Ramène la fenêtre au premier plan (autre lancement, demande du bureau). Sous Wayland il
    /// faut un jeton d'activation ; sans lui la barre des tâches ne fait que signaler la fenêtre.
    pub(super) fn raise_window(&mut self, token: Option<&str>) {
        self.close_mini();
        let Some(w) = self.win.upgrade() else { return };
        let _ = w.show();
        w.window().set_minimized(false);
        w.window().with_winit_window(|window| {
            window.focus_window();
            if !token.is_some_and(|t| activation::activate(window, t)) {
                window.request_user_attention(Some(UserAttentionType::Informational));
            }
        });
    }
}
