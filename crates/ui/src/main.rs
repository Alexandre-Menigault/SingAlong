//! Interface graphique (Slint) du lecteur audio.

mod activation;
mod app;
mod icon;
mod mpris;
mod single_instance;

/// Code généré à partir des fichiers `.slint` : nos règles de lint ne s'y appliquent pas.
mod generated {
    #![allow(unsafe_code, clippy::all, clippy::todo, clippy::dbg_macro)]
    slint::include_modules!();
}
pub use generated::*;

/// Relance le programme avec le moteur de rendu logiciel (si Vulkan est indisponible).
fn relaunch_with_software(instance: Option<single_instance::Guard>) -> ! {
    // Libérer le verrou avant de relancer, sinon la nouvelle instance se croirait en double.
    drop(instance);
    let status = std::env::current_exe()
        .and_then(|exe| {
            std::process::Command::new(exe)
                .args(std::env::args().skip(1))
                .env("SINGALONG_RENDERER", "software")
                .status()
        })
        .map(|s| s.code().unwrap_or(1))
        .unwrap_or(1);
    std::process::exit(status);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    singalong_core::rename::adopt_previous_data();

    // `--db <fichier>` : utiliser une autre base (tests, bibliothèque de démonstration…)
    let mut db = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--db" {
            db = args.next().map(std::path::PathBuf::from);
        }
    }

    // Une seule instance : un second lancement réveille la première et s'arrête là.
    let (instance, listener) = match single_instance::acquire() {
        Ok(single_instance::Instance::First { guard, listener }) => (Some(guard), Some(listener)),
        Ok(single_instance::Instance::AlreadyRunning) => return Ok(()),
        // Sans verrou possible, mieux vaut démarrer quand même.
        Err(e) => {
            eprintln!("singalong: instance unique non garantie : {e}");
            (None, None)
        }
    };

    // Identifiant d'application (= nom du fichier .desktop) : le bureau (KDE) s'en sert pour
    // associer la fenêtre, son icône et le lecteur MPRIS dans la barre des tâches.
    let _ = slint::set_xdg_app_id("singalong");

    // Moteur de rendu : Skia (Vulkan) par défaut ; `SINGALONG_RENDERER=software|skia-vulkan`
    // pour en forcer un autre. Si Vulkan ne démarre pas, on retombe sur le rendu logiciel.
    let forced = std::env::var("SINGALONG_RENDERER").ok();
    let renderer = forced.clone().unwrap_or_else(|| "skia-vulkan".to_owned());
    let selector = slint::BackendSelector::new().backend_name("winit".into());
    let selector = if renderer == "skia-vulkan" {
        selector.renderer_name("skia".into()).require_vulkan()
    } else {
        selector.renderer_name(renderer.clone())
    };
    if let Err(e) = selector.select() {
        eprintln!("Moteur de rendu « {renderer} » indisponible : {e}");
        if forced.is_none() {
            relaunch_with_software(instance);
        }
        return Err(e.into());
    }

    match std::panic::catch_unwind(AppWindow::new) {
        Ok(Ok(window)) => match app::run(window, db, listener) {
            // La fenêtre (et donc Vulkan) n'est créée qu'au démarrage de la boucle d'événements :
            // une erreur de plateforme à ce stade = rendu inutilisable -> rendu logiciel.
            Err(e) if forced.is_none() && e.downcast_ref::<slint::PlatformError>().is_some() => {
                eprintln!("Le rendu « {renderer} » n'a pas pu démarrer ({e}) : bascule sur le rendu logiciel.");
                relaunch_with_software(instance)
            }
            other => other,
        },
        Ok(Err(e)) => {
            eprintln!("Impossible d'initialiser le rendu « {renderer} » : {e}");
            if forced.is_none() {
                relaunch_with_software(instance);
            }
            Err(e.into())
        }
        Err(_) => {
            eprintln!("Le rendu « {renderer} » a échoué au démarrage.");
            if forced.is_none() {
                relaunch_with_software(instance);
            }
            Err("initialisation du rendu impossible".into())
        }
    }
}
