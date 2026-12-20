mod app;
mod git;
mod history_state;
mod loader;
mod ui;

use app::AlberoApp;
use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 600.0])
            .with_min_inner_size([520.0, 360.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Albero",
        options,
        Box::new(|cc| Ok(Box::new(AlberoApp::new(cc)))),
    )
}
