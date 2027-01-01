//! Fenêtre détachée : repère l'inactivité du curseur (immobile depuis 2 s, ou sorti de la
//! fenêtre). En plein écran, l'interface s'efface alors pour ne laisser que les paroles.

use std::rc::Rc;
use std::time::Duration;

use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::keyboard::Key;
use slint::winit_030::winit::keyboard::NamedKey;
use slint::winit_030::EventResult;
use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;
use slint::Timer;
use slint::TimerMode;

use crate::LyricsState;
use crate::LyricsWindow;

const IDLE_DELAY: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub(super) struct IdleWatch {
    window: slint::Weak<LyricsWindow>,
    timer: Rc<Timer>,
}

impl IdleWatch {
    pub(super) fn install(window: &LyricsWindow) -> Self {
        let watch = Self { window: window.as_weak(), timer: Rc::default() };
        let hook = watch.clone();
        window.window().on_winit_window_event(move |_, event| {
            match event {
                WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => {
                    hook.wake()
                }
                // Tab : on parcourt les boutons, il faut les voir.
                WindowEvent::KeyboardInput { event, .. } if event.logical_key == Key::Named(NamedKey::Tab) => {
                    hook.wake()
                }
                WindowEvent::CursorLeft { .. } => hook.sleep(),
                _ => {}
            }
            EventResult::Propagate
        });
        watch.wake();
        watch
    }

    /// Montre l'interface et relance le délai.
    pub(super) fn wake(&self) {
        self.set_idle(false);
        let watch = self.clone();
        self.timer.start(TimerMode::SingleShot, IDLE_DELAY, move || watch.set_idle(true));
    }

    fn sleep(&self) {
        self.timer.stop();
        self.set_idle(true);
    }

    fn set_idle(&self, idle: bool) {
        let Some(w) = self.window.upgrade() else { return };
        let state = w.global::<LyricsState>();
        state.set_idle(idle);
        // Le curseur disparaît avec l'interface.
        let visible = !state.get_immersive();
        w.window().with_winit_window(|window| window.set_cursor_visible(visible));
    }
}
