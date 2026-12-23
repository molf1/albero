use eframe::egui::{self, Rect};

use super::canvas::CanvasCamera;
use super::tree_layout::TreeLayout;

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_scene(
    ui: &egui::Ui,
    layout: &TreeLayout,
    camera: &CanvasCamera,
    viewport: Rect,
    selected_commit_id: Option<&str>,
    head_commit_id: Option<&str>,
    hovered_commit_id: Option<&str>,
    reveal: f32,
    motion_time: f32,
    time: f32,
    debug_positions: bool,
) {
    let reveal = reveal.clamp(0.0, 1.0);
    if reveal <= 0.001 {
        return;
    }
    let painter = ui.painter().with_clip_rect(viewport);
    crate::ui::bonsai::render::paint(
        &painter,
        layout,
        camera,
        viewport,
        selected_commit_id,
        head_commit_id,
        hovered_commit_id,
        reveal,
        time,
        motion_time <= 0.001 || !crate::config::config().scene.motion,
        debug_positions,
    );
}
