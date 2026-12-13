// Release builds on Windows run without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod shell;
mod theme;
mod widgets;

use sharktools::autostart::BACKGROUND_ARG;

fn main() -> eframe::Result {
    // Windows starts SharkTools at sign-in with this argument: no window, just
    // the icon in the notification area.
    let start_hidden = std::env::args().any(|arg| arg == BACKGROUND_ARG);
    // A second copy asks the first to show its window and ends.
    let Some(instance) = shell::single_instance(start_hidden) else { return Ok(()) };
    // Only the copy that stays moves the folders of older versions.
    sharktools::settings::move_old_folders();

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/sharktools.png"))
        .expect("icono incrustado válido");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("SharkTools")
            .with_app_id("sharktools")
            .with_icon(icon)
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([520.0, 480.0])
            .with_visible(!start_hidden),
        ..Default::default()
    };
    eframe::run_native(
        "SharkTools",
        options,
        Box::new(move |cc| Ok(Box::new(app::SharkToolsApp::new(cc, instance, start_hidden)))),
    )
}
