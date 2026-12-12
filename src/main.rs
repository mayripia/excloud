#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

mod api;
mod app;
mod audio;
mod browser_cookies;
mod config;
mod discord;
mod i18n;
mod install;
mod logging;
mod net;
mod secrets;
mod selftest;
mod ui;
mod win;

fn main() -> eframe::Result<()> {
    if std::env::args().any(|arg| arg == "--selftest") {
        match selftest::run() {
            Ok(()) => return Ok(()),
            Err(err) => {
                eprintln!("selftest failed: {err:#}");
                std::process::exit(1);
            }
        }
    }

    if install::update_mode() {
        return install::run_update();
    }

    if install::uninstall_mode() {
        return install::run_uninstall();
    }

    if install::setup_mode() {
        return install::run_setup();
    }

    if std::env::args().any(|arg| arg == "--install") {
        match install::run() {
            Ok(dir) => install::report(&dir),
            Err(err) => install::report_error(&err),
        }
        return Ok(());
    }

    let paths = config::Paths::discover();
    let _log_guard = logging::init(&paths);
    tracing::info!("starting ex/cloud");

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([900.0, 560.0])
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "ex/cloud",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, paths)))),
    )
}

fn load_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/icon-taskbar.png"))
        .ok()?
        .to_rgba8();
    Some(egui::IconData {
        rgba: image.as_raw().clone(),
        width: image.width(),
        height: image.height(),
    })
}
