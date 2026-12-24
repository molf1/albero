// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod bonsai;
mod canvas;
mod minimap;
mod tui;
pub(crate) use albero_core::tree_layout;
mod tree_renderer;

pub use bonsai::layout::{Kind, build_bonsai};

use eframe::egui::{
    self, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

use crate::git::{
    Commit, DiffComparison, DiffContent, DiffLimit, DiffLine, DiffLineKind, FileChangeKind,
    FileDiff, Head,
};
use crate::history_state::{ErrorRecovery, HistoryState, LoadingState};

use bonsai::geom::GP;
use bonsai::render::RenderCache;
use bonsai::spatial::SpatialGrid;
use canvas::CanvasState;
#[cfg(test)]
use canvas::hit_test_node;
use tree_layout::TreeLayout;

pub(crate) fn background() -> Color32 {
    crate::config::theme().background
}
fn primary() -> Color32 {
    crate::config::theme().text
}
fn secondary() -> Color32 {
    crate::config::theme().secondary()
}
fn muted() -> Color32 {
    crate::config::theme().muted
}
fn selected_text() -> Color32 {
    crate::config::theme().selected_text()
}
fn error_color() -> Color32 {
    crate::config::theme().error
}
fn notice_color() -> Color32 {
    crate::config::theme().notice()
}
fn addition() -> Color32 {
    crate::config::theme().addition
}
fn deletion() -> Color32 {
    crate::config::theme().deletion
}
const CANVAS_MARGIN: f32 = 12.0;
const INSPECTOR_MARGIN: f32 = 16.0;
const NARROW_LAYOUT_MIN_WIDTH: f32 = 700.0;
const INSPECTOR_MIN_WIDTH: f32 = 280.0;
const INSPECTOR_MAX_WIDTH: f32 = 380.0;
const INSPECTOR_MAX_HEIGHT: f32 = 620.0;

pub(crate) enum UiAction {
    Retry,
    RetryChanges,
    RetryDiff,
}

#[derive(Default)]
pub(crate) struct HistoryCache {
    layout_key: Option<(u64, usize, usize)>,
    pub(crate) layout: Option<std::sync::Arc<TreeLayout>>,
    min_neighbor: Option<f32>,
    inspector_revealed: bool,
    pub(crate) tree_only: bool,
    pending_clear_selection: bool,
    revealed_generation: Option<u64>,
    banner_error: Option<String>,
    banner_notice: Option<String>,
    inspector_motion: InspectorMotion,
    diff_motion: InspectorMotion,
    pub(crate) last_activity_at: f64,
    last_config_revision: u64,
    last_focused: bool,
    pub(crate) reveal_ready: bool,
    pub(crate) canvas: CanvasState,
    pub(crate) render: RenderCache,
    normal_spatial: Option<SpatialGrid>,
    normal_indices: Vec<usize>,
    #[cfg(test)]
    pub(crate) layout_builds: u64,
}

impl HistoryCache {
    fn ensure_layout(&mut self, state: &HistoryState) {
        let revision = crate::config::revision() as usize;
        let key = (state.generation(), state.commit_count(), revision);
        if self.layout_key != Some(key) {
            let reuse_shared = self
                .layout_key
                .is_none_or(|(_, _, previous_revision)| previous_revision == revision);
            let layout = reuse_shared
                .then(|| state.layout_shared().cloned())
                .flatten()
                .or_else(|| {
                    let history = state.history()?;
                    let repository = state.repository()?;
                    Some(std::sync::Arc::new(TreeLayout::build_from_repository(
                        repository,
                        history,
                        crate::config::config().shape_seed,
                    )))
                });
            self.min_neighbor = layout.as_ref().and_then(|layout| {
                let points: Vec<_> = layout.nodes.iter().map(|node| node.position).collect();
                canvas::min_neighbor_distance(&points)
            });
            let (normal_spatial, normal_indices) = layout
                .as_deref()
                .map(|layout| {
                    let mut points = Vec::new();
                    let mut times = Vec::new();
                    let mut branches = Vec::new();
                    let mut indices = Vec::new();
                    let history = state.history();
                    let skeleton = layout.bonsai.as_ref().map(|scene| &scene.chain_of);
                    for (index, node) in layout.nodes.iter().enumerate() {
                        if skeleton.and_then(|chain_of| chain_of.get(index)).copied()
                            != Some(usize::MAX)
                        {
                            continue;
                        }
                        points.push(GP::new(node.position.x, node.position.y));
                        times.push(
                            history
                                .and_then(|history| history.commits.get(index))
                                .map(|commit| commit.time)
                                .unwrap_or(0),
                        );
                        branches.push(node.branch_index as u32);
                        indices.push(index);
                    }
                    (
                        Some(SpatialGrid::build_with_meta(&points, &times, &branches)),
                        indices,
                    )
                })
                .unwrap_or((None, Vec::new()));
            self.normal_spatial = normal_spatial;
            self.normal_indices = normal_indices;
            self.layout = layout;
            self.layout_key = self.layout.as_ref().map(|_| key);
            if self.layout.is_some() {
                #[cfg(test)]
                {
                    self.layout_builds += 1;
                }
            }
        }
    }
}
const HACK_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Hack-Regular.ttf");

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    fonts.font_data.insert(
        "Hack".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(HACK_REGULAR)),
    );
    for family in [egui::FontFamily::Monospace, egui::FontFamily::Proportional] {
        fonts.families.insert(family, vec!["Hack".to_owned()]);
    }
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context) {
    let theme = crate::config::theme();
    let mut visuals = if theme.is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.panel_fill = theme.background;
    visuals.window_fill = theme.surface;
    visuals.override_text_color = Some(theme.text);
    visuals.selection.bg_fill = theme.selection_bg();
    visuals.selection.stroke.color = theme.selected_text();
    visuals.widgets.hovered.bg_fill = theme.hover_bg();
    visuals.widgets.active.bg_fill = theme.active_bg();
    visuals.window_stroke = Stroke::new(1.0, theme.border);
    ctx.set_theme(if theme.is_light() {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.18;
        style.visuals.window_corner_radius = egui::CornerRadius::ZERO;
        style.visuals.menu_corner_radius = egui::CornerRadius::ZERO;
        style.visuals.window_shadow = egui::epaint::Shadow::NONE;
        style.visuals.popup_shadow = egui::epaint::Shadow::NONE;
        for widget in [
            &mut style.visuals.widgets.noninteractive,
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
            &mut style.visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::ZERO;
        }
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::monospace(11.5));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::monospace(10.5));
        style
            .text_styles
            .insert(egui::TextStyle::Small, FontId::monospace(10.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(11.0));
    });
}

pub(crate) fn render(
    ui: &mut Ui,
    state: &mut HistoryState,
    cache: &mut HistoryCache,
    window_chrome: bool,
    debug_positions: bool,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    if state.repository().is_none() {
        ui.add_space(8.0);
        banners(ui, state, &mut actions);
        welcome(ui, state);
        return actions;
    }
    if state.commit_count() == 0 {
        ui.add_space(8.0);
        banners(ui, state, &mut actions);
        loading_or_empty(ui, state);
        return actions;
    }
    canvas_screen(
        ui,
        state,
        cache,
        &mut actions,
        window_chrome,
        debug_positions,
    );
    actions
}

fn error_frame_colors() -> (Color32, Color32, Color32) {
    error_frame_colors_for(crate::config::theme())
}

fn error_frame_colors_for(theme: &crate::config::Theme) -> (Color32, Color32, Color32) {
    if theme.is_monochrome() {
        (theme.text, theme.background, theme.background)
    } else {
        (theme.error_bg(), theme.error, theme.error)
    }
}

fn notice_frame_colors() -> (Color32, Color32, Color32) {
    let theme = crate::config::theme();
    (theme.notice_bg(), theme.border, theme.notice())
}

fn config_warning_banner(ui: &mut Ui) {
    if let Some(warning) = crate::config::warning() {
        let (fill, border, color) = error_frame_colors();
        tui::panel_colors(ui, Some("config"), fill, border, color, |ui| {
            ui.add(
                egui::Label::new(RichText::new(warning).monospace().size(11.0).color(color)).wrap(),
            );
        });
        ui.add_space(4.0);
    }
}

fn banners(ui: &mut Ui, state: &mut HistoryState, actions: &mut Vec<UiAction>) {
    config_warning_banner(ui);
    if let Some(error) = state.error().cloned() {
        let (fill, border, color) = error_frame_colors();
        let action_hot = if crate::config::theme().is_monochrome() {
            muted()
        } else {
            primary()
        };
        let mut retry = false;
        tui::panel_colors(ui, Some("error"), fill, border, color, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(&error.message)
                            .monospace()
                            .size(11.0)
                            .color(color),
                    )
                    .wrap(),
                );
                if matches!(error.recovery, ErrorRecovery::Retry)
                    && tui::action(ui, "Retry", color, action_hot)
                {
                    retry = true;
                }
            });
        });
        if retry {
            actions.push(UiAction::Retry);
        }
        ui.add_space(4.0);
    }

    if let Some(notice) = state.notice().map(ToOwned::to_owned) {
        let (fill, border, color) = notice_frame_colors();
        let mut dismiss = false;
        tui::panel_colors(ui, Some("hint"), fill, border, color, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(&notice).monospace().size(11.0).color(color))
                        .wrap(),
                );
                if tui::action(ui, "Dismiss", muted(), primary()) {
                    dismiss = true;
                }
            });
        });
        if dismiss {
            state.dismiss_notice();
        }
        ui.add_space(4.0);
    }
}

fn welcome(ui: &mut Ui, state: &HistoryState) {
    ui.vertical_centered(|ui| {
        let appear = ui.ctx().animate_bool_with_time(
            egui::Id::unique("albero-welcome-in"),
            true,
            motion_time(ui.ctx(), 0.45),
        );
        ui.set_opacity(appear);
        ui.add_space((ui.available_height() * 0.24).max(24.0) + (1.0 - appear) * 16.0);
        let max_w = (ui.available_width() - 32.0).max(160.0);
        ui.set_max_width(max_w);
        tui::panel(ui, Some("albero"), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(
                    RichText::new("albero~$")
                        .monospace()
                        .size(11.0)
                        .color(muted()),
                );
                ui.label(
                    RichText::new("Hello World")
                        .monospace()
                        .size(32.0)
                        .strong()
                        .color(primary()),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new("Open Albero inside a Git repository.")
                            .monospace()
                            .size(12.0)
                            .color(secondary()),
                    )
                    .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new("cd into a repository directory and run albero.")
                            .monospace()
                            .size(10.5)
                            .color(muted()),
                    )
                    .wrap(),
                );
                if state.loading() == LoadingState::Initial {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(12.0).color(muted()));
                        ui.label(
                            RichText::new("Opening repository…")
                                .monospace()
                                .size(11.0)
                                .color(secondary()),
                        );
                    });
                }
            });
        });
    });
}

fn loading_or_empty(ui: &mut Ui, state: &HistoryState) {
    ui.vertical_centered(|ui| {
        let appear = ui.ctx().animate_bool_with_time(
            egui::Id::unique("albero-loading-in"),
            true,
            motion_time(ui.ctx(), 0.4),
        );
        ui.set_opacity(appear);
        ui.add_space((ui.available_height() * 0.22).max(24.0) + (1.0 - appear) * 12.0);
        let max_w = (ui.available_width() - 32.0).max(160.0);
        ui.set_max_width(max_w);
        tui::panel(ui, Some("history"), |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if state.loading() == LoadingState::Initial {
                    ui.add(egui::Spinner::new().size(16.0).color(muted()));
                    ui.label(
                        RichText::new("Loading history…")
                            .monospace()
                            .size(12.0)
                            .color(secondary()),
                    );
                } else if state.error().is_some() {
                    ui.label(
                        RichText::new("History is unavailable.")
                            .monospace()
                            .size(13.0)
                            .color(secondary()),
                    );
                } else {
                    ui.label(
                        RichText::new("No commits yet")
                            .monospace()
                            .size(16.0)
                            .color(primary()),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("This repository has no commits to show.")
                                .monospace()
                                .size(11.0)
                                .color(muted()),
                        )
                        .wrap(),
                    );
                }
            });
        });
    });
}

fn canvas_screen(
    ui: &mut Ui,
    state: &mut HistoryState,
    cache: &mut HistoryCache,
    actions: &mut Vec<UiAction>,
    window_chrome: bool,
    debug_positions: bool,
) {
    let viewport = ui.available_rect_before_wrap();
    let ctx = ui.ctx().clone();
    if ui.input(|input| input.key_pressed(egui::Key::F1)) {
        cache.tree_only = !cache.tree_only;
        ctx.request_repaint();
    }
    let tree_only = cache.tree_only;

    cache.ensure_layout(state);
    let layout = cache
        .layout
        .as_ref()
        .expect("layout built for non-empty history");
    let normal_spatial = cache
        .normal_spatial
        .as_ref()
        .expect("normal commit grid built with layout");
    let normal_indices = cache.normal_indices.as_slice();
    let repo_path = state
        .repository()
        .map(|repo| repo.input_path.clone())
        .unwrap_or_default();
    let generation = state.generation();
    let config_revision = crate::config::revision();
    let now = ui.input(|input| input.time);
    let had_events = ui.input(|input| !input.events.is_empty());
    let focused = ui.input(|input| input.focused);
    let focus_changed = cache.last_focused != focused;
    cache.last_focused = focused;
    if had_events
        || focus_changed
        || cache.revealed_generation != Some(generation)
        || cache.last_config_revision != config_revision
    {
        cache.last_activity_at = now;
        cache.last_config_revision = config_revision;
    }
    if cache.revealed_generation != Some(generation) {
        cache.revealed_generation = Some(generation);
        cache.inspector_revealed = false;
        cache.pending_clear_selection = false;
        cache.inspector_motion.reset();
        cache.diff_motion.reset();
    }
    let selected_id = state.selected_commit_id().map(ToOwned::to_owned);
    let active_selected = if cache.inspector_revealed {
        selected_id.clone()
    } else {
        None
    };
    let head_id = state
        .repository()
        .and_then(|repo| head_commit_id(&repo.head))
        .map(ToOwned::to_owned);
    let selected_position = active_selected
        .as_deref()
        .and_then(|id| layout.node(id))
        .map(|node| node.position);
    cache.canvas.ensure_initialized(
        state.generation(),
        state.commit_count(),
        &layout.bounds,
        viewport,
        selected_position,
        crate::ui::bonsai::scale::tree_maturity(state.commit_count()),
        cache.min_neighbor,
    );
    if ui.input(|input| {
        input.key_pressed(egui::Key::Home)
            || (!input.modifiers.ctrl
                && !input.modifiers.command
                && input.key_pressed(egui::Key::R))
    }) {
        cache.canvas.reset_to_initial(viewport);
        ctx.request_repaint();
    }
    let dt = ui.input(|input| input.stable_dt).clamp(0.0, 0.1);
    if cache.canvas.advance(dt) {
        ctx.request_repaint();
    }
    let inspector_screen = selected_id
        .as_deref()
        .and_then(|id| layout.node(id))
        .map(|node| node.position)
        .map(|position| cache.canvas.camera.world_to_screen(position, viewport));
    let motion = motion_time(&ctx, 0.16);
    let cfg = crate::config::config();
    let idle_animating = cfg.scene.idle_animation == crate::config::IdleAnimation::Always
        || (now - cache.last_activity_at) < 2.0;
    if motion > 0.0 && cfg.scene.motion && focused && idle_animating {
        let interval = 1.0 / f64::from(cfg.scene.idle_fps.max(1));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(interval));
    }
    let mut overlays = Vec::with_capacity(6);
    let mut minimap_rect = None;
    if !tree_only {
        let desired_inspector_open = cache.inspector_revealed && selected_id.is_some();
        let open_t = ctx.animate_bool_with_time(
            egui::Id::unique("albero-inspector-open"),
            desired_inspector_open,
            motion_time(&ctx, 0.26),
        );
        if open_t > 0.001 && !desired_inspector_open {
            ctx.request_repaint();
        }
        let hud_in = ctx.animate_bool_with_time(
            egui::Id::unique("albero-top-hud-in"),
            true,
            motion_time(&ctx, 0.4),
        );
        let hud_rect = top_hud_overlay(&ctx, viewport, state, hud_in, window_chrome);
        let banner_rect = banners_overlay(
            &ctx,
            viewport,
            hud_rect,
            state,
            actions,
            &mut cache.banner_error,
            &mut cache.banner_notice,
        );
        let inspector_rects = if open_t > 0.001 && state.selected_commit_id().is_some() {
            inspector_overlay(
                &ctx,
                viewport,
                state,
                actions,
                inspector_screen,
                open_t,
                dt,
                &mut cache.inspector_motion,
                &mut cache.diff_motion,
            )
        } else {
            if open_t <= 0.001 {
                cache.inspector_motion.reset();
                cache.diff_motion.reset();
            }
            None
        };
        let inspector_rect = inspector_rects.map(|(panel, _)| panel);
        if cache.pending_clear_selection && !cache.inspector_revealed && open_t <= 0.001 {
            cache.pending_clear_selection = false;
            cache.inspector_motion.reset();
            cache.diff_motion.reset();
            if state.selected_commit_id().is_some() && state.clear_selection() {
                ctx.request_repaint();
            }
        }
        let status_in = ctx.animate_bool_with_time(
            egui::Id::unique("albero-status-hud-in"),
            true,
            motion_time(&ctx, 0.4),
        );
        let status_rect = status_hud_overlay(&ctx, cache.canvas.camera.zoom, status_in);
        let hint_rect = hint_overlay(&ctx, viewport, status_in);
        let bottom_reserved = status_rect.union(hint_rect);
        minimap_rect = {
            let cfg = crate::config::config();
            let rel_zoom = cache.canvas.camera.zoom / cache.canvas.initial_zoom().max(1e-6);
            (cfg.minimap && minimap::should_show(rel_zoom)).then(|| {
                minimap::layout_rect(
                    viewport,
                    inspector_rect,
                    bottom_reserved,
                    cfg.minimap_corner,
                )
            })
        };
        overlays.push(hud_rect);
        if let Some(rect) = banner_rect {
            overlays.push(rect);
        }
        overlays.push(status_rect);
        overlays.push(hint_rect);
        if let Some(rect) = minimap_rect {
            overlays.push(rect);
        }
        if let Some((panel, diff)) = inspector_rects {
            overlays.push(panel);
            overlays.push(diff);
        }
    }

    let (canvas_rect, response) =
        ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let pointer_pos = ui.input(|input| input.pointer.interact_pos());
    let pointer_in_overlay =
        !tree_only && pointer_pos.is_some_and(|pos| pointer_overlay(pos, &overlays));
    let title_gesture = !tree_only
        && window_chrome
        && ui
            .input(|input| input.pointer.press_origin())
            .is_some_and(|pos| {
                pos.y - canvas_rect.top() < 24.0 && pos.x < canvas_rect.right() - 60.0
            });
    let hover_pos = response.hover_pos();
    let hovered_id = if tree_only || pointer_in_overlay {
        None
    } else {
        hover_pos
            .and_then(|pos| hit_test_commit(&cache.render, &cache.canvas.camera, canvas_rect, pos))
    };

    if !pointer_in_overlay && !title_gesture {
        if response.dragged() {
            let delta = response.drag_delta();
            if delta != Vec2::ZERO {
                cache.canvas.pan_drag(delta);
                ctx.request_repaint();
            }
        }
        if response.hovered() {
            let (scroll_y, zoom_delta) =
                ui.input(|input| (input.smooth_scroll_delta.y, input.zoom_delta()));
            if let Some(pointer) = hover_pos {
                if scroll_y.abs() > 0.01 {
                    let factor = (scroll_y * 0.0018).exp();
                    cache
                        .canvas
                        .smooth_zoom_around(pointer, canvas_rect, factor);
                    ctx.request_repaint();
                } else if (zoom_delta - 1.0).abs() > 0.001 {
                    cache
                        .canvas
                        .smooth_zoom_around(pointer, canvas_rect, zoom_delta);
                    ctx.request_repaint();
                }
            }
        }
    }
    let pointer_on_minimap = pointer_pos
        .zip(minimap_rect)
        .is_some_and(|(pos, rect)| rect.contains(pos));
    if response.dragged() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if pointer_on_minimap || (hovered_id.is_some() && !pointer_in_overlay) {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if !tree_only
        && !title_gesture
        && (response.double_clicked() || response.clicked())
        && let Some(pointer) = response.interact_pointer_pos().or(pointer_pos)
    {
        if let Some(rect) = minimap_rect
            && rect.contains(pointer)
        {
            if let Some(scene) = layout.bonsai.as_ref()
                && let Some(world) = minimap::click_to_world(scene, rect, pointer)
            {
                let zoom = cache.canvas.camera.zoom;
                cache.canvas.focus_on(world, zoom, motion_time(&ctx, 0.18));
                ctx.request_repaint();
            }
        } else {
            let double_clicked = response.double_clicked();
            let hit = if pointer_overlay(pointer, &overlays) {
                None
            } else {
                hit_test_commit(&cache.render, &cache.canvas.camera, canvas_rect, pointer)
            };
            match (double_clicked, hit) {
                (_, Some(commit_id)) if double_clicked => {
                    cache.inspector_revealed = true;
                    cache.pending_clear_selection = false;
                    let target = layout.node(&commit_id).map(|node| node.position);
                    if state.select_commit(&commit_id) {
                        ctx.request_repaint();
                    }
                    if let Some(position) = target {
                        let zoom = cache.canvas.camera.zoom.max(0.85);
                        cache
                            .canvas
                            .focus_on(position, zoom, motion_time(&ctx, 0.38));
                        ctx.request_repaint();
                    }
                }
                (_, Some(commit_id)) => {
                    cache.inspector_revealed = true;
                    cache.pending_clear_selection = false;
                    if state.select_commit(&commit_id) {
                        ctx.request_repaint();
                    }
                }
                (true, None) => {}
                (false, None) => {
                    cache.inspector_revealed = false;
                    cache.pending_clear_selection = state.selected_commit_id().is_some();
                    ctx.request_repaint();
                }
            }
        }
    }

    let background_painter = ui.painter().with_clip_rect(canvas_rect);
    background_painter.rect_filled(canvas_rect, 0.0, background());
    drop(background_painter);
    let reveal = ctx.animate_bool_with_time(
        egui::Id::unique(("albero-tree-reveal", state.generation())),
        true,
        motion_time(&ctx, 0.65),
    );
    cache.reveal_ready = reveal >= 0.999;
    let current_selected = active_selected.clone();
    let time = ui.input(|input| input.time) as f32;
    let (_, max_zoom) = cache.canvas.zoom_range();
    let debug_point_px = if debug_positions {
        if cache.canvas.camera.zoom >= max_zoom * 0.999 {
            4.0
        } else {
            1.0
        }
    } else {
        0.0
    };
    cache.render.tree_only = tree_only;
    tree_renderer::paint_scene(
        ui,
        layout,
        normal_spatial,
        normal_indices,
        &mut cache.render,
        generation,
        repo_path.as_str(),
        &cache.canvas.camera,
        cache.canvas.initial_zoom(),
        canvas_rect,
        minimap_rect,
        current_selected.as_deref(),
        head_id.as_deref(),
        hovered_id.as_deref(),
        reveal,
        motion,
        time,
        debug_point_px,
    );
    if let Some(rect) = minimap_rect
        && let Some(scene) = layout.bonsai.as_ref()
    {
        let minimap_painter = ui.painter().with_clip_rect(canvas_rect);
        minimap::paint(
            &minimap_painter,
            scene,
            &cache.canvas.camera,
            canvas_rect,
            rect,
        );
    }
}

pub(crate) fn paint_idle_particles(
    ui: &mut Ui,
    cache: &HistoryCache,
    viewport: Rect,
    time: f32,
) -> bool {
    let Some(layout) = cache.layout.as_deref() else {
        return false;
    };
    let painter = ui.painter().with_clip_rect(viewport);
    bonsai::render::paint_ambient_overlay(&painter, layout, &cache.canvas.camera, viewport, time);
    true
}

pub(crate) fn motion_time(ctx: &egui::Context, seconds: f32) -> f32 {
    if ctx.global_style().animation_time <= 0.0 {
        0.0
    } else {
        seconds
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
enum CanvasClick {
    None,
    Select(String),
    Focus(String),
    Clear,
}

fn pointer_overlay(pointer: Pos2, overlays: &[Rect]) -> bool {
    overlays.iter().any(|rect| rect.contains(pointer))
}

fn hit_test_commit(
    render: &RenderCache,
    camera: &canvas::CanvasCamera,
    viewport: Rect,
    pointer: Pos2,
) -> Option<String> {
    if let Some(marker) = render.marker_hit(camera, viewport, pointer) {
        return Some(marker.id.clone());
    }
    render
        .label_hit(camera, viewport, pointer)
        .map(ToOwned::to_owned)
}

#[cfg(test)]
fn canvas_click(
    double_clicked: bool,
    pointer: Pos2,
    overlays: &[Rect],
    layout: &TreeLayout,
    camera: &canvas::CanvasCamera,
    viewport: Rect,
) -> CanvasClick {
    if pointer_overlay(pointer, overlays) {
        return CanvasClick::None;
    }
    match hit_test_node(layout, camera, viewport, pointer) {
        Some(node) if double_clicked => CanvasClick::Focus(node.commit_id.clone()),
        Some(node) => CanvasClick::Select(node.commit_id.clone()),
        None if double_clicked => CanvasClick::None,
        None => CanvasClick::Clear,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorDock {
    Left,
    Right,
}

#[derive(Debug, Clone, Default)]
struct InspectorMotion {
    x: f32,
    vx: f32,
    initialized: bool,
}

impl InspectorMotion {
    fn reset(&mut self) {
        self.vx = 0.0;
        self.initialized = false;
    }

    fn advance(&mut self, target: f32, dt: f32, ctx: &egui::Context) -> f32 {
        if !self.initialized {
            self.x = target;
            self.vx = 0.0;
            self.initialized = true;
            return target;
        }
        let dt = dt.clamp(0.0, 0.05);
        if dt > 0.0 {
            let stiffness = 120.0;
            let damping = 22.0;
            let accel = (target - self.x) * stiffness - self.vx * damping;
            self.vx += accel * dt;
            self.x += self.vx * dt;
            if (target - self.x).abs() < 0.05 && self.vx.abs() < 0.4 {
                self.x = target;
                self.vx = 0.0;
            }
        }
        if (target - self.x).abs() > 0.01 || self.vx.abs() > 0.5 {
            ctx.request_repaint();
        }
        self.x
    }
}

fn inspector_layout(viewport: Rect, selected_screen: Option<Pos2>) -> (Rect, InspectorDock) {
    let narrow = viewport.width() < NARROW_LAYOUT_MIN_WIDTH;
    let width = if narrow {
        let max_for_tree = (viewport.width() - 220.0).max(150.0);
        (viewport.width() * 0.47)
            .clamp(200.0, 340.0)
            .min(max_for_tree)
            .min(viewport.width() - CANVAS_MARGIN * 2.0)
    } else {
        (viewport.width() * 0.34)
            .clamp(INSPECTOR_MIN_WIDTH, INSPECTOR_MAX_WIDTH)
            .min((viewport.width() * 0.42).max(220.0))
    };
    let top = viewport.top() + if narrow { 56.0 } else { 52.0 };
    let max_height = (viewport.bottom() - 42.0 - top).max(80.0);
    let height = max_height.min(INSPECTOR_MAX_HEIGHT);
    let dock = if selected_screen.is_some_and(|point| point.x > viewport.center().x) {
        InspectorDock::Left
    } else {
        InspectorDock::Right
    };
    let x = match dock {
        InspectorDock::Left => viewport.left() + INSPECTOR_MARGIN,
        InspectorDock::Right => viewport.right() - INSPECTOR_MARGIN - width,
    };
    (
        Rect::from_min_size(Pos2::new(x, top), Vec2::new(width, height)),
        dock,
    )
}

fn corner_label(repo_name: &str, head: &Head) -> String {
    match head {
        Head::Branch { name, commit } => format!("{repo_name}:{name}@{}", short_id(commit)),
        Head::Detached { commit } => format!("{repo_name}:@{}", short_id(commit)),
        Head::Unborn { branch } => format!("{repo_name}:{branch}"),
    }
}

fn top_hud_overlay(
    ctx: &egui::Context,
    viewport: Rect,
    state: &HistoryState,
    appear: f32,
    window_chrome: bool,
) -> Rect {
    let appear = appear.clamp(0.0, 1.0);
    let Some(repo) = state.repository() else {
        return Rect::NOTHING;
    };
    let text = corner_label(&repo.display_name(), &repo.head);
    let right_reserve = if window_chrome { 68.0 } else { 0.0 };
    let max_width = (viewport.width() - CANVAS_MARGIN * 2.0 - right_reserve).max(80.0);
    let area = egui::Area::new(egui::Id::unique("albero-top-hud"))
        .order(egui::Order::Middle)
        .fixed_pos(Pos2::new(
            viewport.left() + CANVAS_MARGIN,
            viewport.top() + CANVAS_MARGIN - (1.0 - appear) * 6.0,
        ))
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(appear);
            ui.set_max_width(max_width);
            ui.add(
                egui::Label::new(RichText::new(text).monospace().size(11.0).color(primary()))
                    .wrap(),
            );
        });
    area.response.rect
}

fn banners_overlay(
    ctx: &egui::Context,
    viewport: Rect,
    hud_rect: Rect,
    state: &mut HistoryState,
    actions: &mut Vec<UiAction>,
    last_error: &mut Option<String>,
    last_notice: &mut Option<String>,
) -> Option<Rect> {
    let live_error = state.error().map(|error| error.message.clone());
    let live_notice = state.notice().map(ToOwned::to_owned);
    let live = live_error.is_some() || live_notice.is_some();
    let show = live || crate::config::warning().is_some();
    if live_error.is_some() {
        *last_error = live_error;
    }
    if live_notice.is_some() {
        *last_notice = live_notice;
    }
    let open_t = ctx.animate_bool_with_time(
        egui::Id::unique("albero-banners-open"),
        show,
        motion_time(ctx, 0.26),
    );
    if open_t <= 0.001 {
        if !live {
            *last_error = None;
            *last_notice = None;
        }
        return None;
    }
    let eased = open_t.clamp(0.0, 1.0);
    let top = (hud_rect.bottom() + 8.0).min((viewport.bottom() - 48.0).max(viewport.top()))
        - (1.0 - eased) * 10.0;
    let max_width = (viewport.width() - CANVAS_MARGIN * 2.0).clamp(160.0, 620.0);
    let area = egui::Area::new(egui::Id::unique("albero-banners"))
        .order(egui::Order::Middle)
        .fixed_pos(Pos2::new(viewport.left() + CANVAS_MARGIN, top))
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(eased);
            ui.set_max_width(max_width);
            if live {
                banners(ui, state, actions);
            } else {
                static_banners(ui, last_error.as_deref(), last_notice.as_deref());
            }
        });
    Some(area.response.rect)
}

fn static_banners(ui: &mut Ui, error: Option<&str>, notice: Option<&str>) {
    config_warning_banner(ui);
    if let Some(message) = error {
        let (fill, border, color) = error_frame_colors();
        tui::panel_colors(ui, Some("error"), fill, border, color, |ui| {
            ui.add(
                egui::Label::new(RichText::new(message).monospace().size(11.0).color(color)).wrap(),
            );
        });
        ui.add_space(4.0);
    }
    if let Some(message) = notice {
        let (fill, border, color) = notice_frame_colors();
        tui::panel_colors(ui, Some("hint"), fill, border, color, |ui| {
            ui.add(
                egui::Label::new(RichText::new(message).monospace().size(11.0).color(color)).wrap(),
            );
        });
        ui.add_space(4.0);
    }
}

fn status_hud_overlay(ctx: &egui::Context, zoom: f32, appear: f32) -> Rect {
    let appear = appear.clamp(0.0, 1.0);
    let content_in = ctx.animate_bool_with_time(
        egui::Id::unique("albero-status-content"),
        true,
        motion_time(ctx, 0.22),
    );
    let area = egui::Area::new(egui::Id::unique("albero-status-hud"))
        .order(egui::Order::Middle)
        .anchor(
            Align2::LEFT_BOTTOM,
            Vec2::new(CANVAS_MARGIN, -CANVAS_MARGIN + (1.0 - appear) * 6.0),
        )
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(appear * (0.55 + 0.45 * content_in));
            ui.add(
                egui::Label::new(
                    RichText::new(format!("[{:.0}%]", zoom * 100.0))
                        .monospace()
                        .size(10.5)
                        .color(muted()),
                )
                .extend(),
            );
        });
    area.response.rect
}

fn hint_overlay(ctx: &egui::Context, _viewport: Rect, appear: f32) -> Rect {
    let appear = appear.clamp(0.0, 1.0);
    let area = egui::Area::new(egui::Id::unique("albero-f1-hint"))
        .order(egui::Order::Middle)
        .anchor(
            Align2::RIGHT_BOTTOM,
            Vec2::new(-CANVAS_MARGIN, -CANVAS_MARGIN + (1.0 - appear) * 6.0),
        )
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(appear);
            ui.add(
                egui::Label::new(RichText::new("[F1]").monospace().size(10.5).color(muted()))
                    .extend(),
            );
        });
    area.response.rect
}

#[allow(clippy::too_many_arguments)]
fn inspector_overlay(
    ctx: &egui::Context,
    viewport: Rect,
    state: &mut HistoryState,
    actions: &mut Vec<UiAction>,
    selected_screen: Option<Pos2>,
    open_t: f32,
    dt: f32,
    motion: &mut InspectorMotion,
    diff_motion: &mut InspectorMotion,
) -> Option<(Rect, Rect)> {
    let selected_id = state.selected_commit_id().map(ToOwned::to_owned)?;
    let content_in = ctx.animate_bool_with_time(
        egui::Id::unique(("albero-inspector-content", selected_id.as_str())),
        true,
        motion_time(ctx, 0.2),
    );
    let (rect, dock) = inspector_layout(viewport, selected_screen);
    let animated_x = motion.advance(rect.left(), dt, ctx);
    let eased = {
        let t = open_t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let slide = (1.0 - eased) * 26.0;
    let slide_dx = match dock {
        InspectorDock::Left => -slide,
        InspectorDock::Right => slide,
    };
    let total_h = rect.height().max(200.0);
    let compact = total_h < 360.0 || viewport.width() < NARROW_LAYOUT_MIN_WIDTH;
    let gap = 2.0_f32.min(total_h);
    let (top_h, diff_h) = if compact && state.selected_file_path().is_none() {
        let diff_h = 72.0_f32.min((total_h - gap - 120.0).max(40.0));
        ((total_h - gap - diff_h).max(40.0), diff_h)
    } else {
        let top_h = (total_h * 0.46)
            .max(if compact { 150.0 } else { 140.0 })
            .min((total_h - gap - 80.0).max(80.0))
            .min(total_h);
        let diff_h = (total_h - top_h - gap).max(0.0);
        (top_h, diff_h)
    };
    let max_diff_w = (viewport.width() - CANVAS_MARGIN * 2.0).max(rect.width());
    let max_wide = (viewport.width() * 0.84)
        .max(rect.width() + 140.0)
        .min(max_diff_w)
        .max(rect.width());
    let desired_diff_w = if state.selected_file_path().is_some() {
        state
            .diff()
            .map(|diff| diff_needed_width(ctx, diff, rect.width(), max_wide))
            .unwrap_or(rect.width())
    } else {
        rect.width()
    };
    let diff_width = diff_motion
        .advance(desired_diff_w, dt, ctx)
        .clamp(rect.width(), max_diff_w);
    let top_pos = Pos2::new(animated_x + slide_dx, rect.top());
    let diff_base_x = match dock {
        InspectorDock::Left => animated_x,
        InspectorDock::Right => animated_x + rect.width() - diff_width,
    };
    let diff_pos = Pos2::new(diff_base_x + slide_dx, rect.top() + top_h + gap);

    let inner_width = (rect.width() - tui::PANEL_EXTRA_W).max(120.0);
    let inner_height = (top_h - tui::PANEL_EXTRA_H).max(60.0);
    let top_area = egui::Area::new(egui::Id::unique("albero-inspector"))
        .order(egui::Order::Foreground)
        .fixed_pos(top_pos)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(open_t.clamp(0.0, 1.0));
            tui::panel(ui, Some("commit"), |ui| {
                ui.multiply_opacity(content_in);
                ui.set_min_size(Vec2::new(inner_width, inner_height));
                ui.set_max_size(Vec2::new(inner_width, inner_height));
                if compact {
                    egui::ScrollArea::vertical()
                        .id_salt("albero-inspector-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| inspector_panel(ui, state, actions));
                } else {
                    inspector_panel(ui, state, actions);
                }
            });
        });

    let diff_inner_w = (diff_width - tui::PANEL_EXTRA_W).max(120.0);
    let diff_inner_h = (diff_h - tui::PANEL_EXTRA_H).max(50.0);
    let diff_area = egui::Area::new(egui::Id::unique("albero-diff-panel"))
        .order(egui::Order::Foreground)
        .fixed_pos(diff_pos)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_opacity(open_t.clamp(0.0, 1.0));
            tui::panel(ui, Some("diff"), |ui| {
                ui.multiply_opacity(content_in);
                ui.set_min_size(Vec2::new(diff_inner_w, diff_inner_h));
                ui.set_max_size(Vec2::new(diff_inner_w, diff_inner_h));
                diff_panel(ui, state, actions);
            });
        });
    Some((top_area.response.rect, diff_area.response.rect))
}

fn inspector_panel(ui: &mut Ui, state: &mut HistoryState, actions: &mut Vec<UiAction>) {
    let Some(commit_id) = state.selected_commit_id().map(ToOwned::to_owned) else {
        ui.add_space(8.0);
        let prompt = if state.commit_count() == 0 {
            "No commit selected."
        } else {
            "Select a commit to inspect."
        };
        ui.label(
            RichText::new(prompt)
                .monospace()
                .size(12.0)
                .color(secondary()),
        );
        return;
    };

    let (subject, author, timestamp, parent_ids, parent_index) = match state.selected_commit() {
        Some(commit) => (
            commit
                .message
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_owned(),
            if commit.author_name.is_empty() {
                "(unknown)".to_owned()
            } else {
                commit.author_name.clone()
            },
            commit.timestamp,
            commit.parent_ids.clone(),
            state.selected_parent_index(),
        ),
        None => return,
    };

    ui.spacing_mut().item_spacing.y = 3.0;
    ui.label(
        RichText::new(format!("commit {}", short_id(&commit_id)))
            .monospace()
            .strong()
            .size(10.5)
            .color(secondary()),
    );
    let subject = if subject.is_empty() {
        "(no commit message)".to_owned()
    } else {
        subject
    };
    ui.add(
        egui::Label::new(
            RichText::new(subject)
                .monospace()
                .strong()
                .size(12.0)
                .color(primary()),
        )
        .wrap(),
    );
    ui.label(
        RichText::new(format!("{author}  {}", format_date(timestamp)))
            .monospace()
            .size(10.0)
            .color(secondary()),
    );

    let mut clicked_parent = None;
    if parent_ids.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Compare parent:")
                    .monospace()
                    .size(10.5)
                    .color(muted()),
            );
            for (index, parent) in parent_ids.iter().enumerate() {
                let selected = parent_index == Some(index);
                let color = if selected {
                    selected_text()
                } else {
                    secondary()
                };
                if ui
                    .selectable_label(
                        selected,
                        RichText::new(format!("{} {}", index + 1, short_id(parent)))
                            .monospace()
                            .size(10.5)
                            .color(color),
                    )
                    .clicked()
                {
                    clicked_parent = Some(index);
                }
            }
        });
    } else {
        let comparison = if let Some(parent) = parent_ids.first() {
            format!("Compared against parent {}", short_id(parent))
        } else {
            "Root commit · compared against empty tree".to_owned()
        };
        ui.label(
            RichText::new(comparison)
                .monospace()
                .size(10.5)
                .color(muted()),
        );
    }
    if let Some(index) = clicked_parent {
        state.select_parent(index);
    }

    egui::CollapsingHeader::new(
        RichText::new("Commit details")
            .monospace()
            .size(11.0)
            .color(secondary()),
    )
    .id_salt("commit-details")
    .default_open(false)
    .show(ui, |ui| {
        if let Some(commit) = state.selected_commit() {
            commit_details(ui, commit);
        }
    });

    ui.add_space(2.0);
    section_title(ui, "Changed files");
    let files_height = ui.available_height().max(24.0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), files_height),
        Layout::top_down(egui::Align::Min),
        |ui| changed_files_panel(ui, state, actions),
    );
}

fn commit_details(ui: &mut Ui, commit: &Commit) {
    ui.add_space(4.0);
    detail_field(ui, "Commit", &commit.id);
    detail_field(
        ui,
        "Author",
        &identity(&commit.author_name, &commit.author_email),
    );
    detail_label(ui, "Authored", &format_timestamp(commit.author_timestamp));

    if !commit.committer_name.is_empty() || !commit.committer_email.is_empty() {
        detail_field(
            ui,
            "Committer",
            &identity(&commit.committer_name, &commit.committer_email),
        );
    }
    detail_label(ui, "Committed", &format_timestamp(commit.timestamp));

    ui.add_space(6.0);
    section_title(ui, "Parents");
    if commit.parent_ids.is_empty() {
        ui.label(
            RichText::new("(none)")
                .monospace()
                .size(11.0)
                .color(muted()),
        );
    } else {
        for parent in &commit.parent_ids {
            ui.add(
                egui::Label::new(
                    RichText::new(parent)
                        .monospace()
                        .size(10.5)
                        .color(secondary()),
                )
                .wrap(),
            );
        }
    }

    ui.add_space(6.0);
    section_title(ui, "Message");
    let message = if commit.message.is_empty() {
        "(no commit message)"
    } else {
        commit.message.as_str()
    };
    ui.add(
        egui::Label::new(
            RichText::new(message)
                .monospace()
                .size(12.0)
                .color(primary()),
        )
        .wrap(),
    );
    ui.add_space(6.0);
}

fn changed_files_panel(ui: &mut Ui, state: &mut HistoryState, actions: &mut Vec<UiAction>) {
    if state.is_changes_loading() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(11.0).color(muted()));
            ui.label(
                RichText::new("Loading changed files…")
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        });
        return;
    }
    if let Some(error) = state.changes_error().cloned() {
        error_with_retry(ui, &error.message, "Retry", UiAction::RetryChanges, actions);
        return;
    }
    let Some(changes) = state.changes() else {
        ui.label(
            RichText::new("No changed files loaded.")
                .monospace()
                .size(11.0)
                .color(muted()),
        );
        return;
    };
    if changes.truncated {
        ui.label(
            RichText::new(format!(
                "Showing first {} of {} files.",
                changes.files.len(),
                changes.total_files
            ))
            .monospace()
            .size(10.0)
            .color(muted()),
        );
    }
    if changes.files.is_empty() {
        ui.label(
            RichText::new(empty_changes_message(&changes.comparison))
                .monospace()
                .size(11.0)
                .color(muted()),
        );
        return;
    }

    let selected_path = state.selected_file_path().map(ToOwned::to_owned);
    let mut clicked_path = None;
    egui::ScrollArea::vertical()
        .id_salt("changed-files-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for file in &changes.files {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
                let selected = selected_path.as_deref() == Some(file.path.as_slice());
                let hovered = response.hovered();
                let painter = ui.painter().with_clip_rect(rect);
                let sel_t = ui.ctx().animate_bool_with_time(
                    egui::Id::unique(("albero-file-sel", &file.path)),
                    selected,
                    motion_time(ui.ctx(), 0.18),
                );
                let hov_t = ui.ctx().animate_bool_with_time(
                    egui::Id::unique(("albero-file-hov", &file.path)),
                    hovered,
                    motion_time(ui.ctx(), 0.14),
                );
                let alpha = 0.11 * sel_t + 0.035 * hov_t * (1.0 - sel_t * 0.7);
                if alpha > 0.001 {
                    painter.rect_filled(rect, 0.0, {
                        let c = crate::config::theme().text;
                        Color32::from_rgba_unmultiplied(
                            c.r(),
                            c.g(),
                            c.b(),
                            (alpha * 255.0).round() as u8,
                        )
                    });
                }
                paint_changed_file_row(ui, &painter, rect, file, selected);
                if response.clicked() {
                    clicked_path = Some(file.path.clone());
                }
            }
        });
    if let Some(path) = clicked_path {
        state.select_file(&path);
    }
}

fn paint_changed_file_row(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    file: &crate::git::ChangedFile,
    selected: bool,
) {
    let (status, status_color) = match file.change_kind {
        FileChangeKind::Added => ("A", addition()),
        FileChangeKind::Deleted => ("D", deletion()),
        FileChangeKind::Modified => ("M", secondary()),
        FileChangeKind::TypeChanged => ("T", notice_color()),
    };
    let font_path = FontId::monospace(11.0);
    let font_meta = FontId::monospace(9.5);
    let path_color = if selected { selected_text() } else { primary() };
    painter.text(
        Pos2::new(rect.left() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        status,
        FontId::monospace(11.0),
        status_color,
    );

    let meta = changed_file_meta(file);
    let right = rect.right() - 4.0;
    let path_left = rect.left() + 18.0;
    let display = display_path_bytes(&file.path);
    let mut meta_width = if meta.is_empty() {
        0.0
    } else {
        (meta.chars().count() as f32 * 5.8).min(rect.width() * 0.35)
    };
    let natural_path = ui
        .painter()
        .layout_no_wrap(display.clone(), font_path.clone(), path_color)
        .size()
        .x;
    if !meta.is_empty() && path_left + natural_path + 6.0 + meta_width > right {
        meta_width = 0.0;
    }
    if !meta.is_empty() && meta_width > 0.0 {
        let meta_text = elide_text(ui, &meta, &font_meta, muted(), meta_width);
        painter.text(
            Pos2::new(right, rect.center().y),
            Align2::RIGHT_CENTER,
            meta_text,
            font_meta,
            muted(),
        );
    }
    let path_right = (right - meta_width - 6.0).max(path_left);
    if path_right > path_left {
        let elided = elide_text(ui, &display, &font_path, path_color, path_right - path_left);
        painter.text(
            Pos2::new(path_left, rect.center().y),
            Align2::LEFT_CENTER,
            elided,
            font_path,
            path_color,
        );
    }
}

fn changed_file_meta(file: &crate::git::ChangedFile) -> String {
    if file.old_mode != file.new_mode {
        match (file.old_mode, file.new_mode) {
            (Some(old), Some(new)) => format!("{}→{}", format_mode(old), format_mode(new)),
            (None, Some(new)) => format_mode(new),
            (Some(old), None) => format_mode(old),
            (None, None) => String::new(),
        }
    } else if let (Some(old), Some(new)) = (file.old_size, file.new_size) {
        if old == new {
            format_size(new)
        } else {
            format!("{}→{}", format_size(old), format_size(new))
        }
    } else {
        file.new_size
            .or(file.old_size)
            .map(format_size)
            .unwrap_or_default()
    }
}

fn empty_changes_message(comparison: &DiffComparison) -> String {
    match comparison {
        DiffComparison::RootAgainstEmptyTree => {
            "No changed files against the empty tree.".to_owned()
        }
        DiffComparison::Parent { index, .. } => {
            format!("No changed files against parent {}.", index + 1)
        }
    }
}

fn diff_panel(ui: &mut Ui, state: &HistoryState, actions: &mut Vec<UiAction>) {
    if state.selected_file_path().is_none() {
        ui.add_space(10.0);
        ui.label(
            RichText::new("Select a changed file to inspect its diff.")
                .monospace()
                .size(11.0)
                .color(muted()),
        );
        return;
    }
    if state.is_diff_loading() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(11.0).color(muted()));
            ui.label(
                RichText::new("Loading diff…")
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        });
        return;
    }
    if let Some(error) = state.diff_error().cloned() {
        error_with_retry(ui, &error.message, "Retry", UiAction::RetryDiff, actions);
        return;
    }
    let Some(diff) = state.diff() else {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(11.0).color(muted()));
            ui.label(
                RichText::new("Loading diff…")
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        });
        return;
    };
    let appear = ui.ctx().animate_bool_with_time(
        egui::Id::unique((
            "albero-diff-in",
            diff.commit_id.as_str(),
            diff.parent_index,
            &diff.path,
        )),
        true,
        motion_time(ui.ctx(), 0.2),
    );
    ui.scope(|ui| {
        ui.multiply_opacity(appear);
        render_file_diff(ui, diff);
    });
}

fn render_file_diff(ui: &mut Ui, diff: &FileDiff) {
    let (kind_label, kind_color) = match diff.change_kind {
        FileChangeKind::Added => ("added", addition()),
        FileChangeKind::Deleted => ("deleted", deletion()),
        FileChangeKind::Modified => ("modified", secondary()),
        FileChangeKind::TypeChanged => ("type changed", notice_color()),
    };
    ui.add(
        egui::Label::new(
            RichText::new(display_path_bytes(&diff.path))
                .monospace()
                .strong()
                .size(11.5)
                .color(primary()),
        )
        .wrap(),
    );
    let meta = diff_meta(diff);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(kind_label)
                .monospace()
                .size(10.0)
                .color(kind_color),
        );
        if !meta.is_empty() {
            ui.label(RichText::new(meta).monospace().size(10.0).color(muted()));
        }
    });

    match &diff.content {
        DiffContent::Text(text) => {
            if text.hunks.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("No textual changes.")
                        .monospace()
                        .size(11.0)
                        .color(muted()),
                );
                return;
            }
            let digits = diff_gutter_digits(text);
            egui::ScrollArea::both()
                .id_salt("diff-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for hunk in &text.hunks {
                        ui.label(
                            RichText::new(format_hunk_header(
                                hunk.old_start,
                                hunk.old_lines,
                                hunk.new_start,
                                hunk.new_lines,
                            ))
                            .monospace()
                            .size(10.5)
                            .color(notice_color()),
                        );
                        for line in &hunk.lines {
                            ui.label(
                                RichText::new(format_diff_line(line, digits))
                                    .monospace()
                                    .size(10.5)
                                    .color(diff_line_color(line.kind)),
                            );
                            if !line.has_newline {
                                ui.label(
                                    RichText::new("\\ No newline at end of file")
                                        .monospace()
                                        .size(10.0)
                                        .color(muted()),
                                );
                            }
                        }
                    }
                });
        }
        DiffContent::Binary => {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Binary file — text diff is not available.")
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        }
        DiffContent::UnsupportedText => {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Unsupported text encoding — no faithful text diff available.")
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        }
        DiffContent::Submodule => {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Submodule commit change.")
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        }
        DiffContent::Oversized(limit) => {
            ui.add_space(8.0);
            ui.label(
                RichText::new(oversized_message(*limit))
                    .monospace()
                    .size(11.0)
                    .color(secondary()),
            );
        }
    }
}

fn diff_gutter_digits(text: &crate::git::TextDiff) -> usize {
    let mut digits = 2usize;
    for hunk in &text.hunks {
        for line in &hunk.lines {
            for number in [line.old_line, line.new_line].into_iter().flatten() {
                digits = digits.max(number.to_string().len());
            }
        }
    }
    digits
}

fn diff_needed_width(ctx: &egui::Context, diff: &FileDiff, base: f32, max: f32) -> f32 {
    let DiffContent::Text(text) = &diff.content else {
        return base;
    };
    let digits = diff_gutter_digits(text);
    let mut widest = String::new();
    let mut widest_weight = 0.0f32;
    let mut consider = |candidate: String| {
        let weight: f32 = candidate
            .chars()
            .map(|ch| if ch.is_ascii() { 1.0 } else { 1.7 })
            .sum();
        if weight > widest_weight {
            widest_weight = weight;
            widest = candidate;
        }
    };
    for hunk in &text.hunks {
        consider(format_hunk_header(
            hunk.old_start,
            hunk.old_lines,
            hunk.new_start,
            hunk.new_lines,
        ));
        for line in &hunk.lines {
            consider(format_diff_line(line, digits));
            if !line.has_newline {
                consider("\\ No newline at end of file".to_owned());
            }
        }
    }
    if widest_weight <= 0.0 {
        return base;
    }
    let font = FontId::monospace(10.5);
    let measured =
        ctx.fonts_mut(|fonts| fonts.layout_no_wrap(widest, font, Color32::WHITE).size().x);
    let needed = measured + 20.0 + 18.0 + 8.0;
    needed.clamp(base, max)
}

fn diff_meta(diff: &FileDiff) -> String {
    let mut parts = Vec::new();
    if diff.old_mode != diff.new_mode {
        match (diff.old_mode, diff.new_mode) {
            (Some(old), Some(new)) => {
                parts.push(format!("mode {}→{}", format_mode(old), format_mode(new)));
            }
            (None, Some(new)) => parts.push(format!("mode {}", format_mode(new))),
            (Some(old), None) => parts.push(format!("mode {}", format_mode(old))),
            (None, None) => {}
        }
    }
    match (diff.old_size, diff.new_size) {
        (Some(old), Some(new)) if old != new => {
            parts.push(format!("size {}→{}", format_size(old), format_size(new)))
        }
        (Some(size), None) => parts.push(format!("size {}", format_size(size))),
        (None, Some(size)) => parts.push(format!("size {}", format_size(size))),
        (Some(size), Some(_)) => parts.push(format!("size {}", format_size(size))),
        (None, None) => {}
    }
    parts.join(" · ")
}

fn format_mode(mode: u32) -> String {
    format!("{mode:o}")
}

fn format_size(size: u64) -> String {
    const KIB: f64 = 1024.0;
    if size < 1024 {
        format!("{size} B")
    } else if (size as f64) < KIB * KIB {
        format!("{:.1} KiB", size as f64 / KIB)
    } else {
        format!("{:.1} MiB", size as f64 / (KIB * KIB))
    }
}

fn format_hunk_header(old_start: u32, old_lines: u32, new_start: u32, new_lines: u32) -> String {
    fn range(start: u32, count: u32) -> String {
        if count == 1 {
            format!("{start}")
        } else {
            format!("{start},{count}")
        }
    }
    format!(
        "@@ -{} +{} @@",
        range(old_start, old_lines),
        range(new_start, new_lines)
    )
}

fn sanitize_diff_content(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut col = 0usize;
    for ch in content.chars() {
        match ch {
            '\t' => {
                let spaces = 4 - (col % 4);
                for _ in 0..spaces {
                    out.push(' ');
                }
                col += spaces;
            }
            '\r' | '\u{feff}' => {}
            c if c.is_control() => {
                out.push(' ');
                col += 1;
            }
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

fn format_diff_line(line: &DiffLine, digits: usize) -> String {
    let number = match line.kind {
        DiffLineKind::Deletion => line.old_line.or(line.new_line),
        _ => line.new_line.or(line.old_line),
    };
    let number_col = number
        .map(|number| format!("{number:>digits$}"))
        .unwrap_or_else(|| " ".repeat(digits));
    let prefix = match line.kind {
        DiffLineKind::Context => ' ',
        DiffLineKind::Addition => '+',
        DiffLineKind::Deletion => '-',
    };
    format!(
        "{number_col} {prefix}{}",
        sanitize_diff_content(&line.content)
    )
}

fn diff_line_color(kind: DiffLineKind) -> Color32 {
    match kind {
        DiffLineKind::Context => secondary(),
        DiffLineKind::Addition => addition(),
        DiffLineKind::Deletion => deletion(),
    }
}

fn oversized_message(limit: DiffLimit) -> String {
    match limit {
        DiffLimit::BlobBytes { limit } => {
            format!(
                "Diff unavailable: file exceeds the {} limit.",
                format_size(limit as u64)
            )
        }
        DiffLimit::Lines { limit } => {
            format!("Diff unavailable: file exceeds the {limit} line limit.")
        }
        DiffLimit::EditDistance { limit } => {
            format!("Diff unavailable: too many changes beyond the {limit} edit limit.")
        }
        DiffLimit::OutputLines { limit } => {
            format!("Diff unavailable: output exceeds the {limit} line limit.")
        }
        DiffLimit::OutputBytes { limit } => {
            format!(
                "Diff unavailable: output exceeds the {} limit.",
                format_size(limit as u64)
            )
        }
    }
}

fn error_with_retry(
    ui: &mut Ui,
    message: &str,
    button_label: &str,
    action: UiAction,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::Label::new(
                RichText::new(message)
                    .monospace()
                    .size(11.0)
                    .color(error_color()),
            )
            .wrap(),
        );
        if tui::action(ui, button_label, error_color(), primary()) {
            actions.push(action);
        }
    });
}

fn display_path_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < bytes.len() {
        match std::str::from_utf8(&bytes[index..]) {
            Ok(valid) => {
                push_escaped_chars(&mut out, valid);
                break;
            }
            Err(error) => {
                let valid_len = error.valid_up_to();
                if valid_len > 0
                    && let Ok(valid) = std::str::from_utf8(&bytes[index..index + valid_len])
                {
                    push_escaped_chars(&mut out, valid);
                }
                let bad = bytes[index + valid_len];
                out.push_str(&format!("\\x{bad:02x}"));
                index += valid_len + 1;
            }
        }
    }
    out
}

fn push_escaped_chars(out: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
}

fn elide_text(ui: &Ui, text: &str, font: &FontId, color: Color32, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let measure = |value: &str| {
        ui.painter()
            .layout_no_wrap(value.to_owned(), font.clone(), color)
            .size()
            .x
    };
    if measure(text) <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if measure(&candidate) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut out: String = chars[..low].iter().collect();
    out.push('…');
    out
}

fn identity(name: &str, email: &str) -> String {
    match (name.is_empty(), email.is_empty()) {
        (true, true) => "(unknown)".to_owned(),
        (false, true) => name.to_owned(),
        (true, false) => format!("<{email}>"),
        (false, false) => format!("{name} <{email}>"),
    }
}

fn detail_field(ui: &mut Ui, label: &str, value: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(label).monospace().size(10.5).color(muted()));
    ui.add(egui::Label::new(RichText::new(value).monospace().size(11.5).color(primary())).wrap());
}

fn detail_label(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("{label}:"))
                .monospace()
                .size(10.5)
                .color(muted()),
        );
        ui.label(
            RichText::new(value)
                .monospace()
                .size(11.0)
                .color(secondary()),
        );
    });
}

fn section_title(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .monospace()
            .size(11.0)
            .strong()
            .color(secondary()),
    );
    ui.add_space(2.0);
}

fn head_commit_id(head: &Head) -> Option<&str> {
    match head {
        Head::Branch { commit, .. } | Head::Detached { commit } => Some(commit),
        Head::Unborn { .. } => None,
    }
}

fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

fn format_date(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn format_timestamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::tree_layout::TreePoint;
    use super::*;
    use crate::git::{
        Branch, BranchKind, ChangedFile, CommitChanges, CompactCommit, DiffComparison, FullHistory,
        TextDiff,
    };
    use crate::history_state::{HistoryPayload, LoadOutcome, RepositoryInfo, WorkerResponse};

    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Self {
            Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
        }

        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn range(&mut self, bound: usize) -> usize {
            if bound == 0 {
                0
            } else {
                (self.next() % bound as u64) as usize
            }
        }
    }

    fn allocate(rng: &mut Rng, total: usize, buckets: usize) -> Vec<usize> {
        if buckets == 0 {
            return Vec::new();
        }
        let weights: Vec<u64> = (0..buckets).map(|_| 1 + rng.next() % 5).collect();
        let sum: u64 = weights.iter().sum();
        let mut out = Vec::with_capacity(buckets);
        let mut assigned = 0usize;
        for (i, &weight) in weights.iter().enumerate() {
            let share = if i + 1 == buckets {
                total - assigned
            } else {
                ((total as u64 * weight / sum) as usize).min(total - assigned)
            };
            out.push(share);
            assigned += share;
        }
        out
    }

    fn synth_dag(commits: usize, branches: usize, seed: u64) -> (Vec<Vec<usize>>, Vec<usize>) {
        if commits == 0 {
            return (Vec::new(), Vec::new());
        }
        let branch_count = branches.max(1).min(commits);
        let max_side = (commits - 1) / 2;
        let side_count = (branch_count - 1).min(max_side);
        let extra = commits - 1 - 2 * side_count;
        let mut rng = Rng::new(seed);
        let (side_extra, main_extra) = if side_count == 0 {
            (0, extra)
        } else {
            let side_share = (extra as u64 * (30 + rng.range(31)) as u64 / 100) as usize;
            (side_share, extra - side_share)
        };
        let side_lengths: Vec<usize> = allocate(&mut rng, side_extra, side_count)
            .into_iter()
            .map(|extra| 1 + extra)
            .collect();
        let main_slots = 2 * side_count + 1;
        let main_alloc = allocate(&mut rng, main_extra, main_slots);

        let mut chrono: Vec<Vec<usize>> = Vec::with_capacity(commits);
        chrono.push(Vec::new());
        let mut main_head = 0usize;
        let mut side_tips = Vec::with_capacity(side_count);
        for i in 0..side_count {
            for _ in 0..main_alloc[2 * i] {
                let idx = chrono.len();
                chrono.push(vec![main_head]);
                main_head = idx;
            }
            let mut side_head = main_head;
            for _ in 0..side_lengths[i] {
                let idx = chrono.len();
                chrono.push(vec![side_head]);
                side_head = idx;
            }
            side_tips.push(side_head);
            for _ in 0..main_alloc[2 * i + 1] {
                let idx = chrono.len();
                chrono.push(vec![main_head]);
                main_head = idx;
            }
            let idx = chrono.len();
            chrono.push(vec![main_head, side_head]);
            main_head = idx;
        }
        for _ in 0..main_alloc[main_slots - 1] {
            let idx = chrono.len();
            chrono.push(vec![main_head]);
            main_head = idx;
        }
        debug_assert_eq!(chrono.len(), commits);

        let mut tips_chrono = Vec::with_capacity(branch_count);
        tips_chrono.push(main_head);
        tips_chrono.extend(side_tips);
        if tips_chrono.len() < branch_count {
            let mut used = vec![false; commits];
            for &tip in &tips_chrono {
                used[tip] = true;
            }
            for commit in (0..commits).rev() {
                if tips_chrono.len() == branch_count {
                    break;
                }
                if !used[commit] {
                    used[commit] = true;
                    tips_chrono.push(commit);
                }
            }
        }

        let mut parents = vec![Vec::new(); commits];
        for (old, ps) in chrono.into_iter().enumerate() {
            let new = commits - 1 - old;
            parents[new] = ps.into_iter().map(|p| commits - 1 - p).collect();
        }
        let branch_tips = tips_chrono
            .into_iter()
            .map(|tip| commits - 1 - tip)
            .collect();
        (parents, branch_tips)
    }

    fn hex_id(byte: u8) -> String {
        format!("{:040x}", byte)
    }

    fn loaded_state() -> HistoryState {
        let m = hex_id(0xaa);
        let p1 = hex_id(0xb1);
        let p2 = hex_id(0xb2);
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let history = FullHistory {
            commits: vec![
                CompactCommit {
                    id: gix::ObjectId::from_hex(m.as_bytes()).unwrap(),
                    time: 300,
                    author: 0,
                    first_parent: 0,
                    parent_count: 2,
                },
                CompactCommit {
                    id: gix::ObjectId::from_hex(p1.as_bytes()).unwrap(),
                    time: 200,
                    author: 0,
                    first_parent: 2,
                    parent_count: 0,
                },
                CompactCommit {
                    id: gix::ObjectId::from_hex(p2.as_bytes()).unwrap(),
                    time: 100,
                    author: 0,
                    first_parent: 2,
                    parent_count: 0,
                },
            ],
            parents: vec![1, 2],
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        let payload = HistoryPayload {
            repository: RepositoryInfo {
                input_path: "repo".to_owned(),
                worktree: Some(PathBuf::from("repo")),
                git_dir: PathBuf::from("repo/.git"),
                is_bare: false,
                head: Head::Branch {
                    name: "main".to_owned(),
                    commit: m,
                },
                branches: Vec::new(),
                tags: Vec::new(),
            },
            history,

            layout: None,
        };
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Ok(payload)),
        });
        state
    }

    fn changes_payload() -> CommitChanges {
        CommitChanges {
            commit_id: "M".to_owned(),
            comparison: DiffComparison::Parent {
                index: 0,
                parent_id: "P1".to_owned(),
            },
            files: vec![ChangedFile {
                path: b"file.txt".to_vec(),
                change_kind: FileChangeKind::Modified,
                old_mode: Some(0o100644),
                new_mode: Some(0o100644),
                old_oid: Some("old".to_owned()),
                new_oid: Some("new".to_owned()),
                old_size: Some(1),
                new_size: Some(2),
            }],
            total_files: 1,
            truncated: false,
        }
    }

    fn viewport() -> Rect {
        Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(900.0, 600.0))
    }

    fn synthetic_state(n: usize, branches: usize, seed: u64) -> HistoryState {
        let (parents, tips) = synth_dag(n, branches, seed);
        let ids: Vec<String> = (0..n).map(|i| format!("{:040x}", i + 1)).collect();
        let mut flat = Vec::new();
        let mut commits = Vec::with_capacity(n);
        for (i, ps) in parents.iter().enumerate() {
            let first_parent = flat.len() as u32;
            flat.extend(ps.iter().map(|&parent| parent as u32));
            commits.push(CompactCommit {
                id: gix::ObjectId::from_hex(ids[i].as_bytes()).unwrap(),
                time: (n - i) as i64,
                author: 0,
                first_parent,
                parent_count: ps.len() as u16,
            });
        }
        let mut branch_list = Vec::with_capacity(tips.len());
        let mut refs = Vec::with_capacity(tips.len());
        for (i, &tip) in tips.iter().enumerate() {
            let name = if i == 0 {
                "main".to_owned()
            } else {
                format!("branch-{i}")
            };
            branch_list.push(Branch {
                name: name.clone(),
                kind: BranchKind::Local,
                commit: ids[tip].clone(),
            });
            refs.push((name, tip as u32));
        }
        let head_id = ids[tips[0]].clone();
        let payload = HistoryPayload {
            repository: RepositoryInfo {
                input_path: "repo".to_owned(),
                worktree: Some(PathBuf::from("repo")),
                git_dir: PathBuf::from("repo/.git"),
                is_bare: false,
                head: Head::Branch {
                    name: "main".to_owned(),
                    commit: head_id,
                },
                branches: branch_list,
                tags: Vec::new(),
            },
            history: FullHistory {
                commits,
                parents: flat,
                authors: vec!["Author <author@example.com>".to_owned()],
                refs,
            },
            layout: None,
        };
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Ok(payload)),
        });
        state
    }

    fn initialized_cache(state: &HistoryState) -> HistoryCache {
        let mut cache = HistoryCache::default();
        cache.ensure_layout(state);
        let viewport = viewport();
        let bounds = cache.layout.as_ref().unwrap().bounds;
        cache.canvas.ensure_initialized(
            state.generation(),
            state.commit_count(),
            &bounds,
            viewport,
            None,
            crate::ui::bonsai::scale::tree_maturity(state.commit_count()),
            cache.min_neighbor,
        );
        cache
    }

    fn paint_cache(
        cache: &mut HistoryCache,
        state: &HistoryState,
        camera: canvas::CanvasCamera,
        viewport: Rect,
    ) {
        let generation = state.generation();
        let initial_zoom = cache.canvas.initial_zoom();
        let HistoryCache {
            layout,
            normal_spatial,
            normal_indices,
            render,
            ..
        } = cache;
        let layout = layout.as_deref().unwrap();
        let normal_spatial = normal_spatial.as_ref().unwrap();
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let raw = egui::RawInput {
            screen_rect: Some(viewport),
            time: Some(0.0),
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            let painter = ui.painter().with_clip_rect(viewport);
            crate::ui::bonsai::render::paint(
                &painter,
                layout,
                normal_spatial,
                normal_indices,
                render,
                generation,
                "repo",
                &camera,
                viewport,
                None,
                None,
                None,
                None,
                1.0,
                0.0,
                false,
                0.0,
                initial_zoom,
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn layout_cache_is_not_rebuilt_for_selection_parent_file_diff_or_camera_updates() {
        let m = hex_id(0xaa);
        let p1 = hex_id(0xb1);
        let mut state = loaded_state();
        let mut cache = HistoryCache::default();
        cache.ensure_layout(&state);
        let first = cache.layout.as_deref().unwrap() as *const TreeLayout;
        let bounds = cache.layout.as_ref().unwrap().bounds;
        cache.canvas.ensure_initialized(
            state.generation(),
            state.commit_count(),
            &bounds,
            viewport(),
            None,
            1.0,
            None,
        );
        assert_eq!(cache.layout_builds, 1);
        assert_eq!(state.selected_commit_id(), Some(m.as_str()));

        assert!(state.select_commit(&p1));
        cache.ensure_layout(&state);
        assert_eq!(first, cache.layout.as_deref().unwrap() as *const TreeLayout);
        assert_eq!(cache.layout_builds, 1);

        assert!(state.select_commit(&m));
        let changes_request = state.request_selected_changes().unwrap();
        state.apply_response(WorkerResponse {
            generation: changes_request.generation,
            request_id: changes_request.request_id,
            outcome: LoadOutcome::CommitChanges(Ok(CommitChanges {
                commit_id: m.clone(),
                comparison: DiffComparison::Parent {
                    index: 0,
                    parent_id: p1.clone(),
                },
                files: changes_payload().files,
                total_files: 1,
                truncated: false,
            })),
        });
        cache.ensure_layout(&state);
        assert_eq!(first, cache.layout.as_deref().unwrap() as *const TreeLayout);
        assert_eq!(cache.layout_builds, 1);

        assert!(state.select_parent(1));
        cache.ensure_layout(&state);
        assert_eq!(first, cache.layout.as_deref().unwrap() as *const TreeLayout);
        assert_eq!(cache.layout_builds, 1);

        assert!(state.select_parent(0));
        let changes_request = state.request_selected_changes().unwrap();
        state.apply_response(WorkerResponse {
            generation: changes_request.generation,
            request_id: changes_request.request_id,
            outcome: LoadOutcome::CommitChanges(Ok(CommitChanges {
                commit_id: m.clone(),
                comparison: DiffComparison::Parent {
                    index: 0,
                    parent_id: p1,
                },
                files: changes_payload().files,
                total_files: 1,
                truncated: false,
            })),
        });
        assert!(state.select_file(b"file.txt"));
        let diff_request = state.request_selected_file_diff().unwrap();
        let diff = FileDiff {
            commit_id: m,
            parent_index: Some(0),
            path: b"file.txt".to_vec(),
            change_kind: FileChangeKind::Modified,
            old_mode: Some(0o100644),
            new_mode: Some(0o100644),
            old_oid: Some("old".to_owned()),
            new_oid: Some("new".to_owned()),
            old_size: Some(1),
            new_size: Some(2),
            content: DiffContent::Text(TextDiff {
                hunks: Vec::new(),
                old_missing_final_newline: false,
                new_missing_final_newline: false,
            }),
        };
        state.apply_response(WorkerResponse {
            generation: diff_request.generation,
            request_id: diff_request.request_id,
            outcome: LoadOutcome::FileDiff(Ok(diff)),
        });
        cache.ensure_layout(&state);
        assert_eq!(first, cache.layout.as_deref().unwrap() as *const TreeLayout);
        assert_eq!(cache.layout_builds, 1);

        cache
            .canvas
            .smooth_zoom_around(Pos2::new(650.0, 220.0), viewport(), 1.4);
        cache.ensure_layout(&state);
        assert_eq!(first, cache.layout.as_deref().unwrap() as *const TreeLayout);
        assert_eq!(cache.layout_builds, 1);
    }

    #[test]
    fn inspector_opens_on_selection_ignores_inside_clicks_and_closes_on_empty_click() {
        let m = hex_id(0xaa);
        let p1 = hex_id(0xb1);
        let mut state = loaded_state();
        assert_eq!(state.selected_commit_id(), Some(m.as_str()));
        let mut cache = HistoryCache::default();
        cache.ensure_layout(&state);
        let layout = cache.layout.as_ref().unwrap();
        let viewport = viewport();
        let camera = canvas::initial_camera(&layout.bounds, viewport, None, 1.0);
        let merge_screen = camera.world_to_screen(layout.node(&m).unwrap().position, viewport);
        let (inspector_rect, _) = inspector_layout(viewport, Some(merge_screen));

        assert_eq!(
            canvas_click(
                false,
                inspector_rect.center(),
                &[inspector_rect],
                layout,
                &camera,
                viewport,
            ),
            CanvasClick::None
        );
        assert_eq!(state.selected_commit_id(), Some(m.as_str()));

        let p1_screen = camera.world_to_screen(layout.node(&p1).unwrap().position, viewport);
        assert_eq!(
            canvas_click(
                false,
                p1_screen,
                &[inspector_rect],
                layout,
                &camera,
                viewport,
            ),
            CanvasClick::Select(p1.clone())
        );
        assert!(state.select_commit(&p1));
        assert_eq!(state.selected_commit_id(), Some(p1.as_str()));

        let focus_screen = camera.world_to_screen(layout.node(&p1).unwrap().position, viewport);
        assert_eq!(
            canvas_click(
                true,
                focus_screen,
                &[inspector_rect],
                layout,
                &camera,
                viewport,
            ),
            CanvasClick::Focus(p1.clone())
        );

        let mut empty = None;
        for x in [viewport.left() + 4.0, viewport.right() - 4.0] {
            for y in [viewport.top() + 4.0, viewport.bottom() - 4.0] {
                let candidate = Pos2::new(x, y);
                if !inspector_rect.contains(candidate)
                    && hit_test_node(layout, &camera, viewport, candidate).is_none()
                {
                    empty = Some(candidate);
                    break;
                }
            }
        }
        let empty = empty.expect("empty canvas corner");
        assert_eq!(
            canvas_click(false, empty, &[inspector_rect], layout, &camera, viewport,),
            CanvasClick::Clear
        );
        assert!(state.clear_selection());
        assert_eq!(state.selected_commit_id(), None);
        assert!(state.selected_commit().is_none());
        assert!(state.changes().is_none());
        assert!(state.selected_file_path().is_none());
        assert!(state.diff().is_none());
    }

    #[test]
    fn inspector_avoids_selected_commit_and_tree_stays_dominant_on_narrow_windows() {
        let wide = viewport();
        let right_node = Pos2::new(wide.right() - 60.0, wide.center().y);
        let (rect, dock) = inspector_layout(wide, Some(right_node));
        assert_eq!(dock, InspectorDock::Left);
        assert!(!rect.contains(right_node));
        assert!(rect.width() >= INSPECTOR_MIN_WIDTH && rect.width() <= INSPECTOR_MAX_WIDTH);
        assert!(rect.left() >= wide.left() && rect.right() <= wide.right());
        assert!(rect.top() > wide.top() && rect.bottom() <= wide.bottom());

        let left_node = Pos2::new(wide.left() + 60.0, wide.center().y);
        let (rect, dock) = inspector_layout(wide, Some(left_node));
        assert_eq!(dock, InspectorDock::Right);
        assert!(!rect.contains(left_node));

        let narrow = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(600.0, 500.0));
        let node = Pos2::new(narrow.right() - 50.0, narrow.center().y);
        let (rect, dock) = inspector_layout(narrow, Some(node));
        assert_eq!(dock, InspectorDock::Left);
        assert!(!rect.contains(node));
        assert!(narrow.width() - rect.width() > rect.width());
        assert!(rect.height() > 300.0);
        assert!(rect.right() <= narrow.center().x);

        let other = Pos2::new(narrow.left() + 40.0, narrow.center().y);
        let (rect, dock) = inspector_layout(narrow, Some(other));
        assert_eq!(dock, InspectorDock::Right);
        assert!(!rect.contains(other));
    }

    #[test]
    fn side_branch_drawn_marker_hits_itself_at_painted_position() {
        let state = synthetic_state(300, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let initial = cache.canvas.camera;
        let layout = cache.layout.as_deref().unwrap();
        let scene = layout.bonsai.as_ref().unwrap();
        let mut chosen = None;
        for (idx, node) in layout.nodes.iter().enumerate() {
            let Some(cid) = scene.chain_of.get(idx).copied() else {
                continue;
            };
            if cid == usize::MAX || cid == 0 {
                continue;
            }
            let p = node.position;
            let cp = scene.commit_pos[idx];
            let delta = ((p.x - cp.x).powi(2) + (p.y - cp.y).powi(2)).sqrt();
            if delta > 2.0 {
                chosen = Some((idx, node.commit_id.clone(), p, cp));
                break;
            }
        }
        let (idx, id, node_pos, painted_world) = chosen.expect("side branch commit");
        let bounds = layout.bounds;
        let bw = (bounds.max_x - bounds.min_x).max(1.0);
        let bh = (bounds.max_y - bounds.min_y).max(1.0);
        let fit = ((viewport.width() - 112.0).max(40.0) / bw)
            .min((viewport.height() - 112.0).max(40.0) / bh)
            .max(1e-4);
        let zoom = (fit * 2.0).max(initial.zoom * 2.0);
        let center = TreePoint {
            x: (node_pos.x + painted_world.x) * 0.5,
            y: (node_pos.y + painted_world.y) * 0.5,
        };
        let camera = canvas::CanvasCamera::new(center, zoom);
        let painted = camera.world_to_screen(
            TreePoint {
                x: painted_world.x,
                y: painted_world.y,
            },
            viewport,
        );
        assert!(
            viewport.expand(-8.0).contains(painted),
            "painted marker offscreen"
        );
        assert!(
            painted.distance(camera.world_to_screen(node_pos, viewport)) > 4.0,
            "expected side-branch marker displacement"
        );
        paint_cache(&mut cache, &state, camera, viewport);
        assert!(
            viewport.expand(-8.0).contains(painted),
            "side marker {idx} should be drawn"
        );
        assert!(
            cache
                .render
                .markers
                .iter()
                .any(|marker| marker.id == id && marker.pos.distance(painted) < 0.01),
            "side-branch marker should be in the drawn marker list"
        );
        let hit = hit_test_commit(&cache.render, &camera, viewport, painted);
        assert_eq!(hit.as_deref(), Some(id.as_str()));
    }

    #[test]
    fn hidden_commit_is_not_clickable() {
        let state = synthetic_state(300, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let camera = cache.canvas.camera;
        paint_cache(&mut cache, &state, camera, viewport);
        let layout = cache.layout.as_deref().unwrap();
        let scene = layout.bonsai.as_ref().unwrap();
        let mut checked = 0usize;
        for (idx, node) in layout.nodes.iter().enumerate() {
            let Some(cid) = scene.chain_of.get(idx).copied() else {
                continue;
            };
            if cid == usize::MAX || cid == 0 || idx == scene.dag.head {
                continue;
            }
            if scene.dag.commits.get(idx).map(|c| c.kind) != Some(Kind::Normal) {
                continue;
            }
            let point = camera.world_to_screen(node.position, viewport);
            if !viewport.contains(point) {
                continue;
            }
            if cache.render.label_hit(&camera, viewport, point).is_some() {
                continue;
            }
            let hit = hit_test_commit(&cache.render, &camera, viewport, point);
            assert_ne!(
                hit.as_deref(),
                Some(node.commit_id.as_str()),
                "hidden side-branch commit {idx} should not be clickable"
            );
            checked += 1;
        }
        assert!(checked > 0, "expected hidden side-branch commits");
        for point in [
            Pos2::new(viewport.left() + 2.0, viewport.top() + 2.0),
            Pos2::new(viewport.right() - 2.0, viewport.top() + 2.0),
            Pos2::new(viewport.left() + 2.0, viewport.bottom() - 2.0),
            Pos2::new(viewport.right() - 2.0, viewport.bottom() - 2.0),
        ] {
            assert!(
                hit_test_commit(&cache.render, &camera, viewport, point).is_none(),
                "empty canvas point should not hit"
            );
        }
    }

    #[test]
    fn aggregated_marker_center_hits_representative_at_drawn_center() {
        let state = synthetic_state(5000, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let initial = cache.canvas.camera;
        let bounds = cache.layout.as_ref().unwrap().bounds;
        let camera = canvas::CanvasCamera::new(bounds.center(), initial.zoom * 2.1);
        paint_cache(&mut cache, &state, camera, viewport);
        let layout = cache.layout.as_deref().unwrap();
        let zoom = camera.zoom.max(1e-6);
        let half_w = viewport.width() * 0.5 / zoom;
        let half_h = viewport.height() * 0.5 / zoom;
        let view = tree_layout::TreeBounds {
            min_x: camera.center.x - half_w,
            min_y: camera.center.y - half_h,
            max_x: camera.center.x + half_w,
            max_y: camera.center.y + half_h,
        };
        let normal_indices = cache.normal_indices.clone();
        let items = cache
            .normal_spatial
            .as_ref()
            .unwrap()
            .visible_cells_indexed(view, 3.0, zoom);
        let mut checked = 0usize;
        for (agg, sub_rep) in items {
            if agg.count < 2 {
                continue;
            }
            let Some(&rep) = normal_indices.get(sub_rep) else {
                continue;
            };
            let screen = camera.world_to_screen(
                TreePoint {
                    x: agg.center.x,
                    y: agg.center.y,
                },
                viewport,
            );
            if !viewport.expand(-4.0).contains(screen) {
                continue;
            }
            let expected = layout.nodes[rep].commit_id.as_str();
            assert!(
                cache
                    .render
                    .markers
                    .iter()
                    .any(|marker| marker.id == expected && marker.pos.distance(screen) < 0.01),
                "aggregated marker should be listed at agg.center"
            );
            let hit = hit_test_commit(&cache.render, &camera, viewport, screen);
            assert_eq!(
                hit.as_deref(),
                Some(expected),
                "aggregated cell center should hit its representative"
            );
            checked += 1;
        }
        assert!(checked > 0, "expected aggregated markers");
    }

    fn assert_all_markers_centers_hit(
        cache: &HistoryCache,
        camera: canvas::CanvasCamera,
        viewport: Rect,
    ) {
        let markers = cache.render.markers.clone();
        assert!(!markers.is_empty(), "expected drawn markers");
        for marker in &markers {
            let hit = hit_test_commit(&cache.render, &camera, viewport, marker.pos);
            assert_eq!(
                hit.as_deref(),
                Some(marker.id.as_str()),
                "marker center {:?} should hit its own id",
                marker.pos
            );
        }
        let mut empty_checked = 0usize;
        for ix in 0..=24 {
            for iy in 0..=16 {
                let point = Pos2::new(
                    viewport.left() + viewport.width() * ix as f32 / 24.0,
                    viewport.top() + viewport.height() * iy as f32 / 16.0,
                );
                if cache.render.marker_hit(&camera, viewport, point).is_some()
                    || cache.render.label_hit(&camera, viewport, point).is_some()
                {
                    continue;
                }
                assert!(
                    hit_test_commit(&cache.render, &camera, viewport, point).is_none(),
                    "nothing drawn at {point:?} should not hit"
                );
                empty_checked += 1;
            }
        }
        assert!(empty_checked > 0, "expected empty canvas points");
    }

    #[test]
    fn every_drawn_marker_center_hits_itself_and_empty_space_misses() {
        let state = synthetic_state(5000, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let initial = cache.canvas.camera;
        paint_cache(&mut cache, &state, initial, viewport);
        assert_all_markers_centers_hit(&cache, initial, viewport);

        let bounds = cache.layout.as_ref().unwrap().bounds;
        let zoomed = canvas::CanvasCamera::new(bounds.center(), initial.zoom * 2.1);
        paint_cache(&mut cache, &state, zoomed, viewport);
        assert_all_markers_centers_hit(&cache, zoomed, viewport);
    }

    #[test]
    fn idle_frames_keep_drawn_markers_and_labels() {
        let state = synthetic_state(300, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let camera = cache.canvas.camera;
        cache.render.static_only = true;
        paint_cache(&mut cache, &state, camera, viewport);
        cache.render.static_only = false;
        let markers = cache.render.markers.clone();
        assert!(
            !markers.is_empty(),
            "static idle frame should collect markers"
        );
        let marker = markers[0].clone();
        assert_eq!(
            hit_test_commit(&cache.render, &camera, viewport, marker.pos).as_deref(),
            Some(marker.id.as_str())
        );

        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let raw = egui::RawInput {
            screen_rect: Some(viewport),
            time: Some(1.0),
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            assert!(paint_idle_particles(ui, &cache, viewport, 1.0));
        });
        output.textures_delta.clear();
        assert_eq!(cache.render.markers, markers);
        assert_eq!(
            hit_test_commit(&cache.render, &camera, viewport, marker.pos).as_deref(),
            Some(marker.id.as_str()),
            "idle frames must keep the cached drawn-marker list"
        );
    }

    #[test]
    fn commit_hover_ring_appears_in_same_frame() {
        let state = synthetic_state(300, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let initial_zoom = cache.canvas.initial_zoom();
        let layout = cache.layout.as_deref().unwrap();
        let scene = layout.bonsai.as_ref().unwrap();
        let head = scene.dag.head;
        let target_idx = (0..layout.nodes.len())
            .find(|&idx| {
                idx != head
                    && scene.chain_of.get(idx).copied() == Some(0)
                    && scene
                        .dag
                        .commits
                        .get(idx)
                        .is_some_and(|commit| commit.kind == Kind::Normal)
            })
            .expect("normal trunk commit");
        let target_id = layout.nodes[target_idx].commit_id.clone();
        let target_world = scene.commit_pos[target_idx];
        let camera = canvas::CanvasCamera::new(
            TreePoint {
                x: target_world.x,
                y: target_world.y,
            },
            initial_zoom * 2.5,
        );
        let target_screen = camera.world_to_screen(
            TreePoint {
                x: target_world.x,
                y: target_world.y,
            },
            viewport,
        );
        let shapes_for_hover;
        {
            let HistoryCache {
                layout,
                normal_spatial,
                normal_indices,
                render,
                ..
            } = &mut cache;
            let layout = layout.as_deref().unwrap();
            let normal_spatial = normal_spatial.as_ref().unwrap();
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(1.0);
            let mut run = |time: f64, hovered: Option<&str>| {
                let raw = egui::RawInput {
                    screen_rect: Some(viewport),
                    time: Some(time),
                    predicted_dt: 1.0 / 60.0,
                    focused: true,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(raw, |ui| {
                    let painter = ui.painter().with_clip_rect(viewport);
                    crate::ui::bonsai::render::paint(
                        &painter,
                        layout,
                        normal_spatial,
                        normal_indices,
                        render,
                        state.generation(),
                        "repo",
                        &camera,
                        viewport,
                        None,
                        None,
                        None,
                        hovered,
                        1.0,
                        0.0,
                        false,
                        0.0,
                        initial_zoom,
                    );
                });
                output.textures_delta.clear();
                output.shapes
            };
            let _ = run(0.0, None);
            shapes_for_hover = run(0.001, Some(target_id.as_str()));
        }
        assert!(
            cache
                .render
                .markers
                .iter()
                .any(|marker| marker.id == target_id),
            "target marker should be drawn"
        );
        let hover_alpha = shapes_for_hover
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle)
                    if circle.center.distance(target_screen) < 0.01
                        && (circle.stroke.width - 1.0).abs() < 0.05 =>
                {
                    Some(circle.stroke.color.a())
                }
                _ => None,
            })
            .max()
            .unwrap_or(0);
        assert!(
            hover_alpha > 140,
            "hover ring should be visible immediately, got alpha {hover_alpha}"
        );
    }

    #[test]
    fn tree_only_hides_annotations_and_f1_toggles_it() {
        let mut state = synthetic_state(300, 6, 7);
        let mut cache = initialized_cache(&state);
        let viewport = viewport();
        let camera = cache.canvas.camera;
        paint_cache(&mut cache, &state, camera, viewport);
        assert!(!cache.render.markers.is_empty());
        assert!(cache.render.label_hit_count() > 0);
        let marker = cache.render.markers[0].clone();

        cache.render.tree_only = true;
        paint_cache(&mut cache, &state, camera, viewport);
        assert!(cache.render.markers.is_empty());
        assert_eq!(cache.render.label_hit_count(), 0);
        assert!(
            cache
                .render
                .marker_hit(&camera, viewport, marker.pos)
                .is_none()
        );
        assert!(
            cache
                .render
                .label_hit(&camera, viewport, marker.pos)
                .is_none()
        );
        assert!(cache.render.has_tree_mesh(), "tree must stay visible");

        cache.render.tree_only = false;
        paint_cache(&mut cache, &state, camera, viewport);
        assert!(!cache.render.markers.is_empty());
        assert!(cache.render.label_hit_count() > 0);

        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let raw = egui::RawInput {
            screen_rect: Some(viewport),
            time: Some(0.0),
            focused: true,
            events: vec![egui::Event::Key {
                key: egui::Key::F1,
                physical_key: Some(egui::Key::F1),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            let _ = crate::ui::render(ui, &mut state, &mut cache, false, false);
        });
        output.textures_delta.clear();
        assert!(cache.tree_only);
        assert!(cache.render.markers.is_empty());
        assert_eq!(cache.render.label_hit_count(), 0);
        assert!(cache.render.has_tree_mesh());
    }

    #[test]
    fn corner_label_formats_repo_branch_and_short_hash() {
        assert_eq!(
            corner_label(
                "albero",
                &Head::Branch {
                    name: "develop/M5".to_owned(),
                    commit: "de84237abcdef".to_owned(),
                }
            ),
            "albero:develop/M5@de84237"
        );
        assert_eq!(
            corner_label(
                "albero",
                &Head::Detached {
                    commit: "abcdef123456".to_owned(),
                }
            ),
            "albero:@abcdef1"
        );
        assert_eq!(
            corner_label(
                "albero",
                &Head::Unborn {
                    branch: "main".to_owned(),
                }
            ),
            "albero:main"
        );
    }

    #[test]
    fn theme_uses_square_tui_frames_without_shadows() {
        let ctx = egui::Context::default();
        crate::ui::apply_theme(&ctx);
        let style = ctx.global_style();
        let visuals = &style.visuals;
        assert_eq!(visuals.window_corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(visuals.menu_corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(visuals.window_shadow, egui::epaint::Shadow::NONE);
        assert_eq!(visuals.popup_shadow, egui::epaint::Shadow::NONE);
        for widget in [
            &visuals.widgets.noninteractive,
            &visuals.widgets.inactive,
            &visuals.widgets.hovered,
            &visuals.widgets.active,
            &visuals.widgets.open,
        ] {
            assert_eq!(widget.corner_radius, egui::CornerRadius::ZERO);
        }
    }

    #[test]
    fn monochrome_error_frames_invert_while_colour_themes_keep_error_tint() {
        let mono = crate::config::theme_by_name("default").expect("default theme");
        let (fill, border, text) = error_frame_colors_for(&mono);
        assert_eq!(fill, mono.text);
        assert_eq!(border, mono.background);
        assert_eq!(text, mono.background);
        assert_ne!(fill, text);
        let paper = crate::config::theme_by_name("paper").expect("paper theme");
        let (fill, border, text) = error_frame_colors_for(&paper);
        assert_eq!(fill, paper.error_bg());
        assert_eq!(border, paper.error);
        assert_eq!(text, paper.error);
    }

    #[test]
    fn byte_paths_and_hunk_headers_render_deterministically() {
        assert_eq!(
            display_path_bytes(b"dir with space/caf\xc3\xa9.txt"),
            "dir with space/caf\u{e9}.txt"
        );
        assert_eq!(display_path_bytes(b"bad\xffname\n"), "bad\\xffname\\n");
        assert_eq!(format_hunk_header(1, 1, 1, 1), "@@ -1 +1 @@");
        assert_eq!(format_hunk_header(325, 0, 325, 3), "@@ -325,0 +325,3 @@");
        assert_eq!(format_hunk_header(15, 6, 15, 6), "@@ -15,6 +15,6 @@");
        assert_eq!(format_mode(0o100644), "100644");
        assert_eq!(format_mode(0o120000), "120000");
        assert_eq!(
            oversized_message(DiffLimit::OutputBytes { limit: 1024 * 1024 }),
            "Diff unavailable: output exceeds the 1.0 MiB limit."
        );
    }
}
