use eframe::egui;

use crate::git::{Repository, RepositoryOverview};
use crate::ui;

pub struct AlberoApp {
    path_input: String,
    overview: Option<RepositoryOverview>,
    error: Option<String>,
}

impl AlberoApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::apply_theme(&cc.egui_ctx);
        Self {
            path_input: String::new(),
            overview: None,
            error: None,
        }
    }

    fn open_repository(&mut self) {
        let path = self.path_input.trim();
        if path.is_empty() {
            self.overview = None;
            self.error = Some("enter a repository path".to_owned());
            return;
        }
        match Repository::open(path).and_then(|repository| repository.overview()) {
            Ok(overview) => {
                self.overview = Some(overview);
                self.error = None;
            }
            Err(err) => {
                self.overview = None;
                self.error = Some(err.to_string());
            }
        }
    }
}

impl eframe::App for AlberoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(10.0);
            if ui::path_bar(ui, &mut self.path_input) {
                self.open_repository();
            }
            if let Some(error) = &self.error {
                ui.add_space(6.0);
                ui::error(ui, error);
            }
            if let Some(overview) = &self.overview {
                ui.add_space(12.0);
                ui::overview(ui, overview);
            } else {
                ui::placeholder(ui);
            }
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::BACKGROUND.to_normalized_gamma_f32()
    }
}
