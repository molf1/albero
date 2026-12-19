use eframe::egui;

use crate::ui;

pub struct AlberoApp;

impl AlberoApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::apply_theme(&cc.egui_ctx);
        Self
    }
}

impl eframe::App for AlberoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, ui::placeholder);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::BACKGROUND.to_normalized_gamma_f32()
    }
}
