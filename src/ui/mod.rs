use eframe::egui::{self, Color32, RichText};

pub(crate) const BACKGROUND: Color32 = Color32::from_rgb(11, 15, 12);
const ACCENT: Color32 = Color32::from_rgb(126, 217, 87);
const MUTED: Color32 = Color32::from_rgb(122, 138, 126);

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(visuals);
}

pub fn placeholder(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.38);
        ui.label(
            RichText::new("Albero")
                .monospace()
                .size(36.0)
                .strong()
                .color(ACCENT),
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new("Git history grows here.")
                .monospace()
                .size(15.0)
                .color(MUTED),
        );
    });
}
