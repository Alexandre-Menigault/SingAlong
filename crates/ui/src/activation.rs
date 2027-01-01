//! Activation Wayland (`xdg_activation_v1`). Une application ne peut pas prendre le focus
//! d'elle-même : il lui faut un jeton, que le bureau donne au programme qu'on vient de lancer
//! (`XDG_ACTIVATION_TOKEN`). La seconde instance le transmet à la première, qui le présente ici.
//! winit ne sait pas le faire pour une fenêtre déjà ouverte.

use slint::winit_030::winit::raw_window_handle::HasDisplayHandle;
use slint::winit_030::winit::raw_window_handle::HasWindowHandle;
use slint::winit_030::winit::raw_window_handle::RawDisplayHandle;
use slint::winit_030::winit::raw_window_handle::RawWindowHandle;
use slint::winit_030::winit::window::Window;
use wayland_client::backend::Backend;
use wayland_client::backend::ObjectId;
use wayland_client::globals::registry_queue_init;
use wayland_client::globals::GlobalListContents;
use wayland_client::protocol::wl_registry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::Connection;
use wayland_client::Dispatch;
use wayland_client::Proxy;
use wayland_client::QueueHandle;
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1;
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgActivationV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &XdgActivationV1,
        _: xdg_activation_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Active `window` avec `token`. Renvoie `false` hors Wayland ou si le compositeur ne sait pas.
#[allow(unsafe_code)] // Seul moyen de parler au compositeur sur la connexion et la surface de winit.
pub fn activate(window: &Window, token: &str) -> bool {
    let (Ok(display), Ok(handle)) = (window.display_handle(), window.window_handle()) else { return false };
    let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(handle)) = (display.as_raw(), handle.as_raw())
    else {
        return false;
    };
    // SAFETY : les deux pointeurs viennent de winit et restent valides tant que `window` est
    // empruntée ; la connexion créée ici ne possède pas l'affichage et ne le ferme donc pas.
    let (backend, surface) = unsafe {
        (
            Backend::from_foreign_display(display.display.as_ptr().cast()),
            ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()),
        )
    };
    let conn = Connection::from_backend(backend);
    let Ok(surface) = surface.and_then(|id| WlSurface::from_id(&conn, id)) else { return false };
    let Ok((globals, queue)) = registry_queue_init::<State>(&conn) else { return false };
    let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&queue.handle(), 1..=1, ()) else { return false };
    activation.activate(token.to_owned(), &surface);
    activation.destroy();
    conn.flush().is_ok()
}
