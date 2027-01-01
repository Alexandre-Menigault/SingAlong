//! Icône des fenêtres (barre de titre, barre des tâches).
//!
//! Posée directement sur la fenêtre winit : la propriété `icon` de Slint n'est pas appliquée
//! pour les images intégrées au binaire. winit ne sait le faire que sous X11 ; sous Wayland,
//! on passe par `xdg_toplevel_icon_v1`. Si le compositeur ne connaît pas ce protocole, il
//! reste l'icône du fichier `.desktop`.

use std::fs;
use std::fs::File;
use std::io::Write;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::time::Duration;

use singalong_core::covers::decode_rgba;
use slint::winit_030::winit::platform::wayland::WindowExtWayland;
use slint::winit_030::winit::raw_window_handle::HasDisplayHandle;
use slint::winit_030::winit::raw_window_handle::RawDisplayHandle;
use slint::winit_030::winit::window::Icon;
use slint::winit_030::winit::window::Window;
use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;
use wayland_client::backend::Backend;
use wayland_client::backend::ObjectId;
use wayland_client::delegate_noop;
use wayland_client::globals::registry_queue_init;
use wayland_client::globals::GlobalListContents;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_registry;
use wayland_client::protocol::wl_shm;
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::Connection;
use wayland_client::Dispatch;
use wayland_client::Proxy;
use wayland_client::QueueHandle;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1;
use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_v1::XdgToplevelIconV1;

const ICON_PNG: &[u8] = include_bytes!("../ui/icons/app.png");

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

delegate_noop!(State: ignore WlShm);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore XdgToplevelIconManagerV1);
delegate_noop!(State: XdgToplevelIconV1);

/// Pixels RGBA -> `wl_shm::Format::Argb8888` : octets B, G, R, A, couleurs prémultipliées.
fn to_argb8888(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let alpha = u16::from(p[3]);
            let premultiply = |c: u8| u8::try_from((u16::from(c) * alpha + 127) / 255).unwrap_or(u8::MAX);
            [premultiply(p[2]), premultiply(p[1]), premultiply(p[0]), p[3]]
        })
        .collect()
}

/// Fichier anonyme à partager avec le compositeur : créé puis aussitôt retiré du disque.
fn shared_file(content: &[u8]) -> std::io::Result<File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let path = dir.join(format!("singalong-icon-{}", std::process::id()));
    let mut file = File::options().read(true).write(true).create_new(true).open(&path)?;
    fs::remove_file(&path)?;
    file.write_all(content)?;
    Ok(file)
}

/// Pose l'icône (carrée) par `xdg_toplevel_icon_v1`. `None` hors Wayland ou si le compositeur
/// ne sait pas.
#[allow(unsafe_code)] // Seul moyen de parler au compositeur sur la connexion et la fenêtre de winit.
fn apply_wayland(window: &Window, rgba: &[u8], size: u32) -> Option<()> {
    let display = window.display_handle().ok()?;
    let RawDisplayHandle::Wayland(display) = display.as_raw() else { return None };
    let toplevel = window.xdg_toplevel()?;
    // SAFETY : les deux pointeurs viennent de winit et restent valides tant que `window` est
    // empruntée ; la connexion créée ici ne possède pas l'affichage et ne le ferme donc pas.
    let (backend, toplevel) = unsafe {
        (
            Backend::from_foreign_display(display.display.as_ptr().cast()),
            ObjectId::from_ptr(XdgToplevel::interface(), toplevel.as_ptr().cast()),
        )
    };
    let conn = Connection::from_backend(backend);
    let toplevel = XdgToplevel::from_id(&conn, toplevel.ok()?).ok()?;
    let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let manager = globals.bind::<XdgToplevelIconManagerV1, _, _>(&qh, 1..=1, ()).ok()?;
    let shm = globals.bind::<WlShm, _, _>(&qh, 1..=1, ()).ok()?;

    let pixels = to_argb8888(rgba);
    let len = i32::try_from(pixels.len()).ok()?;
    let side = i32::try_from(size).ok()?;
    let file = shared_file(&pixels).ok()?;
    let pool = shm.create_pool(file.as_fd(), len, &qh, ());
    let buffer = pool.create_buffer(0, side, side, side.checked_mul(4)?, wl_shm::Format::Argb8888, &qh, ());

    let icon = manager.create_icon(&qh, ());
    icon.add_buffer(&buffer, 1);
    manager.set_icon(&toplevel, Some(&icon));
    // L'ordre compte : le tampon ne doit pas être détruit avant l'icône.
    icon.destroy();
    buffer.destroy();
    pool.destroy();
    manager.destroy();
    conn.flush().ok()?;
    // L'icône prend effet au prochain `commit` de la surface.
    window.request_redraw();
    Some(())
}

fn apply(window: &slint::Window) {
    let Some(t) = decode_rgba(ICON_PNG) else { return };
    window.with_winit_window(|w| {
        if apply_wayland(w, &t.rgba, t.width).is_none() {
            // X11 (sans effet sous Wayland).
            if let Ok(icon) = Icon::from_rgba(t.rgba.clone(), t.width, t.height) {
                w.set_window_icon(Some(icon));
            }
        }
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb8888_is_premultiplied_bgra() {
        assert_eq!(to_argb8888(&[255, 128, 0, 255]), [0, 128, 255, 255]);
        assert_eq!(to_argb8888(&[255, 255, 255, 128]), [128, 128, 128, 128]);
        assert_eq!(to_argb8888(&[10, 20, 30, 0]), [0, 0, 0, 0]);
    }
}
