mod graph;

use eframe::egui::{self, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Ui, Vec2};

use crate::git::{
    Commit, DiffComparison, DiffContent, DiffLimit, DiffLine, DiffLineKind, FileChangeKind,
    FileDiff, Head,
};
use crate::history_state::{ErrorRecovery, HistoryState, LoadingState};

pub(crate) const BACKGROUND: Color32 = Color32::from_rgb(11, 15, 12);
const PRIMARY: Color32 = Color32::from_rgb(232, 239, 233);
const SECONDARY: Color32 = Color32::from_rgb(142, 154, 145);
const MUTED: Color32 = Color32::from_rgb(104, 115, 107);
const SELECTED_TEXT: Color32 = Color32::from_rgb(250, 252, 250);
const ERROR: Color32 = Color32::from_rgb(226, 134, 118);
const NOTICE: Color32 = Color32::from_rgb(176, 190, 180);
const ERROR_BG: Color32 = Color32::from_rgb(26, 16, 15);
const NOTICE_BG: Color32 = Color32::from_rgb(16, 21, 17);
const ADDITION: Color32 = Color32::from_rgb(132, 190, 138);
const DELETION: Color32 = Color32::from_rgb(212, 132, 128);
const WIDE_LAYOUT_MIN_WIDTH: f32 = 780.0;

pub(crate) enum UiAction {
    Refresh,
    Retry,
    RestartHistory,
    LoadMore,
    RetryChanges,
    RetryDiff,
}

pub(crate) struct HistoryCache {
    scene_key: Option<(u64, usize, usize)>,
    scene: graph::GraphScene,
    inspector_collapsed: bool,
    #[cfg(test)]
    pub(crate) scene_builds: u64,
}

impl Default for HistoryCache {
    fn default() -> Self {
        Self {
            scene_key: None,
            scene: graph::GraphScene::default(),
            inspector_collapsed: false,
            #[cfg(test)]
            scene_builds: 0,
        }
    }
}

impl HistoryCache {
    fn scene_for<'a>(&'a mut self, state: &HistoryState) -> &'a graph::GraphScene {
        let total_rows = state.commit_count();
        let key = (state.generation(), state.pages().len(), total_rows);
        if self.scene_key != Some(key) {
            self.scene =
                graph::GraphScene::from_pages_with_continuation(state.pages(), state.graph_state());
            self.scene_key = Some(key);
            #[cfg(test)]
            {
                self.scene_builds += 1;
            }
        }
        &self.scene
    }
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    visuals.selection.bg_fill = Color32::from_rgb(44, 54, 47);
    visuals.selection.stroke.color = SELECTED_TEXT;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(28, 35, 30);
    visuals.widgets.active.bg_fill = Color32::from_rgb(38, 46, 40);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(visuals);
}

pub(crate) fn render(
    ui: &mut Ui,
    state: &mut HistoryState,
    cache: &mut HistoryCache,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    ui.add_space(8.0);
    let narrow = ui.available_width() < WIDE_LAYOUT_MIN_WIDTH;
    header(ui, state, &mut actions, narrow, cache);
    banners(ui, state, &mut actions);

    if state.repository().is_none() {
        welcome(ui, state);
    } else if state.commit_count() == 0 {
        loading_or_empty(ui, state);
    } else {
        main_content(ui, state, &mut actions, cache);
    }
    actions
}

fn header(
    ui: &mut Ui,
    state: &HistoryState,
    actions: &mut Vec<UiAction>,
    narrow: bool,
    cache: &mut HistoryCache,
) {
    let Some(repo) = state.repository() else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(repo.display_name())
                .monospace()
                .strong()
                .size(13.0)
                .color(PRIMARY),
        );
        ui.label(
            RichText::new(head_summary(&repo.head))
                .monospace()
                .size(11.5)
                .color(SECONDARY),
        );
        if ui
            .add_enabled(!state.is_loading(), egui::Button::new("Refresh"))
            .clicked()
        {
            actions.push(UiAction::Refresh);
        }
        if narrow {
            let label = if cache.inspector_collapsed {
                "Show inspector"
            } else {
                "Hide inspector"
            };
            if ui.button(label).clicked() {
                cache.inspector_collapsed = !cache.inspector_collapsed;
                ui.ctx().request_repaint();
            }
        }
    });
    ui.add_space(4.0);
    ui.separator();
}

fn banners(ui: &mut Ui, state: &mut HistoryState, actions: &mut Vec<UiAction>) {
    if let Some(error) = state.error().cloned() {
        egui::Frame::default()
            .fill(ERROR_BG)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&error.message)
                            .monospace()
                            .size(11.5)
                            .color(ERROR),
                    );
                    match error.recovery {
                        ErrorRecovery::Retry => {
                            if ui.button("Retry").clicked() {
                                actions.push(UiAction::Retry);
                            }
                        }
                        ErrorRecovery::RestartHistory => {
                            if ui.button("Restart history").clicked() {
                                actions.push(UiAction::RestartHistory);
                            }
                        }
                        ErrorRecovery::None => {}
                    }
                });
            });
        ui.add_space(4.0);
    }

    if let Some(notice) = state.notice().map(ToOwned::to_owned) {
        egui::Frame::default()
            .fill(NOTICE_BG)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(notice).monospace().size(11.5).color(NOTICE));
                    if ui.small_button("Dismiss").clicked() {
                        state.dismiss_notice();
                    }
                });
            });
        ui.add_space(4.0);
    }
}

fn welcome(ui: &mut Ui, state: &HistoryState) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(24.0));
        ui.label(
            RichText::new("albero~$")
                .monospace()
                .size(11.0)
                .color(MUTED),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new("Hello World")
                .monospace()
                .size(38.0)
                .strong()
                .color(PRIMARY),
        );
        ui.add_space(12.0);
        ui.label(
            RichText::new("Open Albero inside a Git repository.")
                .monospace()
                .size(13.0)
                .color(SECONDARY),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("cd into a repository directory and run albero.")
                .monospace()
                .size(11.0)
                .color(MUTED),
        );
        if state.loading() == LoadingState::Initial {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                ui.label(
                    RichText::new("Opening repository…")
                        .monospace()
                        .size(11.5)
                        .color(SECONDARY),
                );
            });
        }
    });
}

fn loading_or_empty(ui: &mut Ui, state: &HistoryState) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.26).max(24.0));
        if state.loading() == LoadingState::Initial {
            ui.add(egui::Spinner::new().size(16.0).color(MUTED));
            ui.add_space(8.0);
            ui.label(
                RichText::new("Loading history…")
                    .monospace()
                    .size(12.5)
                    .color(SECONDARY),
            );
        } else if state.error().is_some() {
            ui.label(
                RichText::new("History is unavailable.")
                    .monospace()
                    .size(14.0)
                    .color(SECONDARY),
            );
        } else {
            ui.label(
                RichText::new("No commits yet")
                    .monospace()
                    .size(18.0)
                    .color(PRIMARY),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new("This repository has no commits to show.")
                    .monospace()
                    .size(12.0)
                    .color(MUTED),
            );
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MainLayout {
    Wide {
        history_width: f32,
        inspector_width: f32,
    },
    Narrow {
        history_height: f32,
        inspector_height: f32,
    },
    NarrowInspectorHidden,
}

fn main_layout(width: f32, height: f32, spacing: f32, inspector_collapsed: bool) -> MainLayout {
    if width >= WIDE_LAYOUT_MIN_WIDTH {
        let inspector_width = (width * 0.36)
            .clamp(300.0, 400.0)
            .min((width - 300.0).max(260.0));
        let history_width = (width - inspector_width - spacing).max(240.0);
        MainLayout::Wide {
            history_width,
            inspector_width,
        }
    } else if inspector_collapsed {
        MainLayout::NarrowInspectorHidden
    } else {
        let history_height = (height * 0.56).clamp(130.0, (height - 110.0).max(130.0));
        let inspector_height = (height - history_height - 6.0).max(0.0);
        MainLayout::Narrow {
            history_height,
            inspector_height,
        }
    }
}

fn main_content(
    ui: &mut Ui,
    state: &mut HistoryState,
    actions: &mut Vec<UiAction>,
    cache: &mut HistoryCache,
) {
    let width = ui.available_width();
    let height = ui.available_height();
    match main_layout(
        width,
        height,
        ui.spacing().item_spacing.x,
        cache.inspector_collapsed,
    ) {
        MainLayout::Wide {
            history_width,
            inspector_width,
        } => {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(history_width, height),
                    Layout::top_down(egui::Align::Min),
                    |ui| history_panel(ui, state, actions, cache),
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    Vec2::new(inspector_width, height),
                    Layout::top_down(egui::Align::Min),
                    |ui| inspector_panel(ui, state, actions),
                );
            });
        }
        MainLayout::NarrowInspectorHidden => {
            ui.allocate_ui_with_layout(
                Vec2::new(width, height),
                Layout::top_down(egui::Align::Min),
                |ui| history_panel(ui, state, actions, cache),
            );
        }
        MainLayout::Narrow {
            history_height,
            inspector_height,
        } => {
            ui.vertical(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(width, history_height),
                    Layout::top_down(egui::Align::Min),
                    |ui| history_panel(ui, state, actions, cache),
                );
                ui.add_space(3.0);
                ui.separator();
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), inspector_height),
                    Layout::top_down(egui::Align::Min),
                    |ui| inspector_panel(ui, state, actions),
                );
            });
        }
    }
}

fn history_panel(
    ui: &mut Ui,
    state: &mut HistoryState,
    actions: &mut Vec<UiAction>,
    cache: &mut HistoryCache,
) {
    let total_rows = state.commit_count();
    if total_rows == 0 {
        return;
    }

    let scene = cache.scene_for(state);
    let selected_id = state.selected_commit_id().map(ToOwned::to_owned);
    let footer_height = 28.0;
    let list_height = (ui.available_height() - footer_height).max(48.0);
    let list_width = ui.available_width();

    let mut clicked_commit = None;
    let mut near_bottom = false;

    ui.allocate_ui_with_layout(
        Vec2::new(list_width, list_height),
        Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let output = egui::ScrollArea::vertical()
                .id_salt(("history-scroll", state.generation()))
                .auto_shrink([false, false])
                .show_rows(ui, graph::ROW_HEIGHT, total_rows, |ui, row_range| {
                    let content_top =
                        ui.max_rect().top() - row_range.start as f32 * graph::ROW_HEIGHT;
                    let content_left = ui.max_rect().left();
                    let mut row_clicked = None;

                    for row_index in row_range {
                        let Some(row) = row_for_index(state.pages(), row_index) else {
                            continue;
                        };
                        let commit = &row.commit;
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), graph::ROW_HEIGHT),
                            Sense::click(),
                        );
                        let is_selected = selected_id.as_deref() == Some(commit.id.as_str());
                        let anim_time = ui.ctx().global_style().animation_time.clamp(0.0, 0.08);
                        let selected_t = ui.ctx().animate_bool_with_time(
                            ui.scope_id().with(("history-select", commit.id.as_str())),
                            is_selected,
                            anim_time,
                        );
                        let hovered = response.hovered();
                        let alpha =
                            (selected_t * 0.11 + if hovered { 0.035 } else { 0.0 }).min(0.16);
                        let painter = ui.painter().with_clip_rect(rect);
                        if alpha > 0.0 {
                            painter.rect_filled(
                                rect,
                                0.0,
                                Color32::from_rgba_unmultiplied(
                                    255,
                                    255,
                                    255,
                                    (alpha * 255.0).round() as u8,
                                ),
                            );
                        }
                        if response.clicked() {
                            row_clicked = Some(commit.id.clone());
                        }
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }

                        let subject_color = if is_selected { SELECTED_TEXT } else { PRIMARY };
                        paint_row_text(ui, &painter, rect, scene.width, commit, subject_color);
                    }

                    let clip = ui.clip_rect();
                    let graph_clip = Rect::from_min_max(
                        Pos2::new(content_left, clip.top()),
                        Pos2::new(
                            (content_left + scene.width).min(clip.right()),
                            clip.bottom(),
                        ),
                    );
                    graph::paint_scene(
                        ui.painter(),
                        &scene,
                        Pos2::new(content_left, content_top),
                        graph_clip,
                        selected_id.as_deref(),
                    );

                    row_clicked
                });

            near_bottom = total_rows > 0
                && output.content_size.y > 0.0
                && output.state.clamped_offset().y + output.inner_rect.height()
                    >= output.content_size.y - graph::ROW_HEIGHT * 4.0;
            clicked_commit = output.inner;
        },
    );

    if let Some(commit_id) = clicked_commit {
        if state.select_commit(&commit_id) {
            ui.ctx().request_repaint();
        }
    }

    let mut manual_load_more = false;
    ui.horizontal(|ui| {
        if state.loading() == LoadingState::More {
            ui.add(egui::Spinner::new().size(11.0).color(MUTED));
            ui.label(
                RichText::new("Loading more commits…")
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
            );
        } else if state.error().is_some() {
            ui.label(
                RichText::new("History loading paused")
                    .monospace()
                    .size(11.0)
                    .color(MUTED),
            );
        } else if state.end_of_history() {
            ui.label(
                RichText::new("End of history")
                    .monospace()
                    .size(11.0)
                    .color(MUTED),
            );
        } else {
            if ui.small_button("Load more").clicked() {
                actions.push(UiAction::LoadMore);
                manual_load_more = true;
            }
            ui.label(
                RichText::new("Scroll for more")
                    .monospace()
                    .size(10.5)
                    .color(MUTED),
            );
        }
    });

    if near_bottom
        && !manual_load_more
        && !state.end_of_history()
        && !state.is_loading()
        && state.error().is_none()
        && state.cursor().is_some()
    {
        actions.push(UiAction::LoadMore);
    }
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
                .color(SECONDARY),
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

    ui.add_space(4.0);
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
                .size(12.5)
                .color(PRIMARY),
        )
        .wrap(),
    );
    ui.label(
        RichText::new(format!(
            "{}  {}  {}",
            short_id(&commit_id),
            author,
            format_date(timestamp)
        ))
        .monospace()
        .size(10.5)
        .color(SECONDARY),
    );

    let mut clicked_parent = None;
    if parent_ids.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Compare parent:")
                    .monospace()
                    .size(10.5)
                    .color(MUTED),
            );
            for (index, parent) in parent_ids.iter().enumerate() {
                let selected = parent_index == Some(index);
                let color = if selected { SELECTED_TEXT } else { SECONDARY };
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
                .color(MUTED),
        );
    }
    if let Some(index) = clicked_parent {
        state.select_parent(index);
    }

    egui::CollapsingHeader::new(
        RichText::new("Commit details")
            .monospace()
            .size(11.0)
            .color(SECONDARY),
    )
    .id_salt("commit-details")
    .default_open(false)
    .show(ui, |ui| {
        if let Some(commit) = state.selected_commit() {
            commit_details(ui, commit);
        }
    });

    ui.add_space(4.0);
    section_title(ui, "Changed files");
    let remaining = ui.available_height().max(0.0);
    let files_height = (remaining * 0.32)
        .clamp(52.0, 160.0)
        .min((remaining - 44.0).max(40.0));
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), files_height),
        Layout::top_down(egui::Align::Min),
        |ui| changed_files_panel(ui, state, actions),
    );
    ui.add_space(3.0);
    ui.separator();
    let diff_height = ui.available_height().max(48.0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), diff_height),
        Layout::top_down(egui::Align::Min),
        |ui| diff_panel(ui, state, actions),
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
        ui.label(RichText::new("(none)").monospace().size(11.0).color(MUTED));
    } else {
        for parent in &commit.parent_ids {
            ui.add(
                egui::Label::new(
                    RichText::new(parent)
                        .monospace()
                        .size(10.5)
                        .color(SECONDARY),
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
    ui.add(egui::Label::new(RichText::new(message).monospace().size(12.0).color(PRIMARY)).wrap());
    ui.add_space(6.0);
}

fn changed_files_panel(ui: &mut Ui, state: &mut HistoryState, actions: &mut Vec<UiAction>) {
    if state.is_changes_loading() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(11.0).color(MUTED));
            ui.label(
                RichText::new("Loading changed files…")
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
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
                .color(MUTED),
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
            .color(MUTED),
        );
    }
    if changes.files.is_empty() {
        ui.label(
            RichText::new(empty_changes_message(&changes.comparison))
                .monospace()
                .size(11.0)
                .color(MUTED),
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
                let alpha: f32 = if selected {
                    0.11
                } else if hovered {
                    0.035
                } else {
                    0.0
                };
                if alpha > 0.0 {
                    painter.rect_filled(
                        rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(
                            255,
                            255,
                            255,
                            (alpha * 255.0).round() as u8,
                        ),
                    );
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
        FileChangeKind::Added => ("A", ADDITION),
        FileChangeKind::Deleted => ("D", DELETION),
        FileChangeKind::Modified => ("M", SECONDARY),
        FileChangeKind::TypeChanged => ("T", NOTICE),
    };
    let font_path = FontId::monospace(11.0);
    let font_meta = FontId::monospace(9.5);
    let path_color = if selected { SELECTED_TEXT } else { PRIMARY };
    painter.text(
        Pos2::new(rect.left() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        status,
        FontId::monospace(11.0),
        status_color,
    );

    let meta = changed_file_meta(file);
    let right = rect.right() - 4.0;
    let meta_width = if meta.is_empty() {
        0.0
    } else {
        (meta.chars().count() as f32 * 5.8).min(rect.width() * 0.35)
    };
    if !meta.is_empty() && meta_width > 0.0 {
        let meta_text = elide_text(ui, &meta, &font_meta, MUTED, meta_width);
        painter.text(
            Pos2::new(right, rect.center().y),
            Align2::RIGHT_CENTER,
            meta_text,
            font_meta,
            MUTED,
        );
    }
    let path_left = rect.left() + 18.0;
    let path_right = (right - meta_width - 6.0).max(path_left);
    if path_right > path_left {
        let display = display_path_bytes(&file.path);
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
                .color(MUTED),
        );
        return;
    }
    if state.is_diff_loading() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(11.0).color(MUTED));
            ui.label(
                RichText::new("Loading diff…")
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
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
            ui.add(egui::Spinner::new().size(11.0).color(MUTED));
            ui.label(
                RichText::new("Loading diff…")
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
            );
        });
        return;
    };
    render_file_diff(ui, diff);
}

fn render_file_diff(ui: &mut Ui, diff: &FileDiff) {
    let (kind_label, kind_color) = match diff.change_kind {
        FileChangeKind::Added => ("added", ADDITION),
        FileChangeKind::Deleted => ("deleted", DELETION),
        FileChangeKind::Modified => ("modified", SECONDARY),
        FileChangeKind::TypeChanged => ("type changed", NOTICE),
    };
    ui.add(
        egui::Label::new(
            RichText::new(display_path_bytes(&diff.path))
                .monospace()
                .strong()
                .size(11.5)
                .color(PRIMARY),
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
            ui.label(RichText::new(meta).monospace().size(10.0).color(MUTED));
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
                        .color(MUTED),
                );
                return;
            }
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
                            .color(NOTICE),
                        );
                        for line in &hunk.lines {
                            ui.label(
                                RichText::new(format_diff_line(line))
                                    .monospace()
                                    .size(10.5)
                                    .color(diff_line_color(line.kind)),
                            );
                            if !line.has_newline {
                                ui.label(
                                    RichText::new("\\ No newline at end of file")
                                        .monospace()
                                        .size(10.0)
                                        .color(MUTED),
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
                    .color(SECONDARY),
            );
        }
        DiffContent::UnsupportedText => {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Unsupported text encoding — no faithful text diff available.")
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
            );
        }
        DiffContent::Submodule => {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Submodule commit change.")
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
            );
        }
        DiffContent::Oversized(limit) => {
            ui.add_space(8.0);
            ui.label(
                RichText::new(oversized_message(*limit))
                    .monospace()
                    .size(11.0)
                    .color(SECONDARY),
            );
        }
    }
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

fn format_diff_line(line: &DiffLine) -> String {
    let old_col = line
        .old_line
        .map(|number| format!("{number:>4}"))
        .unwrap_or_else(|| "    ".to_owned());
    let new_col = line
        .new_line
        .map(|number| format!("{number:>4}"))
        .unwrap_or_else(|| "    ".to_owned());
    let prefix = match line.kind {
        DiffLineKind::Context => ' ',
        DiffLineKind::Addition => '+',
        DiffLineKind::Deletion => '-',
    };
    format!("{old_col} {new_col} {prefix}{}", line.content)
}

fn diff_line_color(kind: DiffLineKind) -> Color32 {
    match kind {
        DiffLineKind::Context => SECONDARY,
        DiffLineKind::Addition => ADDITION,
        DiffLineKind::Deletion => DELETION,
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
        ui.label(RichText::new(message).monospace().size(11.0).color(ERROR));
        if ui.button(button_label).clicked() {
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
                if valid_len > 0 {
                    if let Ok(valid) = std::str::from_utf8(&bytes[index..index + valid_len]) {
                        push_escaped_chars(&mut out, valid);
                    }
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

fn paint_row_text(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    graph_width: f32,
    commit: &Commit,
    subject_color: Color32,
) {
    let font_subject = FontId::monospace(12.0);
    let font_meta = FontId::monospace(10.5);
    let left = rect.left() + graph_width + 6.0;
    let right = rect.right() - 6.0;
    let sha_width = 54.0;
    let date_width = 78.0;
    let author_width = (rect.width() * 0.18).clamp(50.0, 110.0);
    let sha_left = right - sha_width;
    let date_left = sha_left - date_width;
    let author_left = date_left - author_width;
    let subject_left = left.max(rect.left() + 4.0);
    let subject_right = (author_left - 8.0).max(subject_left);

    if subject_right > subject_left {
        let subject = commit.message.lines().next().unwrap_or("").trim();
        let subject = if subject.is_empty() {
            "(no commit message)"
        } else {
            subject
        };
        let elided = elide_text(
            ui,
            subject,
            &font_subject,
            subject_color,
            subject_right - subject_left,
        );
        painter.text(
            Pos2::new(subject_left, rect.center().y),
            Align2::LEFT_CENTER,
            elided,
            font_subject,
            subject_color,
        );
    }

    let author = if commit.author_name.is_empty() {
        "(unknown)"
    } else {
        commit.author_name.as_str()
    };
    let author_text = elide_text(
        ui,
        author,
        &font_meta,
        SECONDARY,
        (author_width - 8.0).max(0.0),
    );
    painter.text(
        Pos2::new(author_left, rect.center().y),
        Align2::LEFT_CENTER,
        author_text,
        font_meta.clone(),
        SECONDARY,
    );
    painter.text(
        Pos2::new(date_left, rect.center().y),
        Align2::LEFT_CENTER,
        format_date(commit.timestamp),
        font_meta.clone(),
        SECONDARY,
    );
    painter.text(
        Pos2::new(sha_left, rect.center().y),
        Align2::LEFT_CENTER,
        short_id(&commit.id),
        font_meta,
        SECONDARY,
    );
}

fn row_for_index(pages: &[crate::git::GraphPage], row: usize) -> Option<&crate::git::GraphRow> {
    let page_index =
        pages.partition_point(|page| page.rows.last().is_some_and(|last_row| last_row.row < row));
    let page = pages.get(page_index)?;
    let first_row = page.rows.first()?.row;
    page.rows.get(row.checked_sub(first_row)?)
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
        let mid = (low + high + 1) / 2;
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
    ui.label(RichText::new(label).monospace().size(10.5).color(MUTED));
    ui.add(egui::Label::new(RichText::new(value).monospace().size(11.5).color(PRIMARY)).wrap());
}

fn detail_label(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("{label}:"))
                .monospace()
                .size(10.5)
                .color(MUTED),
        );
        ui.label(RichText::new(value).monospace().size(11.0).color(SECONDARY));
    });
}

fn section_title(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .monospace()
            .size(11.0)
            .strong()
            .color(SECONDARY),
    );
    ui.add_space(2.0);
}

fn head_summary(head: &Head) -> String {
    match head {
        Head::Branch { name, commit } => format!("branch {name} at {}", short_id(commit)),
        Head::Detached { commit } => format!("detached at {}", short_id(commit)),
        Head::Unborn { branch } => format!("unborn {branch}"),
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

    use super::*;
    use crate::git::{ChangedFile, CommitChanges, DiffComparison, GraphState, TextDiff};
    use crate::history_state::{
        FirstPagePayload, LoadOutcome, PagePayload, RepositoryInfo, WorkerResponse,
    };

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.to_owned(),
            author_name: "Author".to_owned(),
            author_email: "author@example.com".to_owned(),
            author_timestamp: 100,
            committer_name: "Committer".to_owned(),
            committer_email: "committer@example.com".to_owned(),
            timestamp: 100,
            message: format!("subject {id}\n\nbody"),
            parent_ids: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    fn loaded_state() -> HistoryState {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let mut graph_state = GraphState::new();
        let graph_page = graph_state.layout_page(vec![
            commit("M", &["P1", "P2"]),
            commit("P1", &[]),
            commit("P2", &[]),
        ]);
        let payload = FirstPagePayload {
            repository: RepositoryInfo {
                input_path: "repo".to_owned(),
                worktree: Some(PathBuf::from("repo")),
                git_dir: PathBuf::from("repo/.git"),
                is_bare: false,
                head: Head::Branch {
                    name: "main".to_owned(),
                    commit: "M".to_owned(),
                },
            },
            page: PagePayload {
                graph_page,
                next_cursor: None,
                has_more: false,
            },
        };
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Ok(payload)),
        });
        state
    }

    #[test]
    fn scene_cache_is_not_rebuilt_for_selection_parent_file_or_diff_updates() {
        let mut state = loaded_state();
        let mut cache = HistoryCache::default();
        let first = cache.scene_for(&state) as *const graph::GraphScene;
        assert_eq!(cache.scene_builds, 1);
        assert_eq!(state.selected_commit_id(), Some("M"));

        assert!(state.select_commit("P1"));
        let second = cache.scene_for(&state) as *const graph::GraphScene;
        assert_eq!(first, second);
        assert_eq!(cache.scene_builds, 1);

        assert!(state.select_commit("M"));
        let changes_request = state.request_selected_changes().unwrap();
        let changes = CommitChanges {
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
        };
        state.apply_response(WorkerResponse {
            generation: changes_request.generation,
            request_id: changes_request.request_id,
            outcome: LoadOutcome::CommitChanges(Ok(changes)),
        });
        let after_changes = cache.scene_for(&state) as *const graph::GraphScene;
        assert_eq!(first, after_changes);
        assert_eq!(cache.scene_builds, 1);

        assert!(state.select_parent(1));
        let after_parent = cache.scene_for(&state) as *const graph::GraphScene;
        assert_eq!(first, after_parent);
        assert_eq!(cache.scene_builds, 1);

        assert!(state.select_parent(0));
        let changes_request = state.request_selected_changes().unwrap();
        let changes = CommitChanges {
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
        };
        state.apply_response(WorkerResponse {
            generation: changes_request.generation,
            request_id: changes_request.request_id,
            outcome: LoadOutcome::CommitChanges(Ok(changes)),
        });
        assert!(state.select_file(b"file.txt"));
        let diff_request = state.request_selected_file_diff().unwrap();
        let diff = FileDiff {
            commit_id: "M".to_owned(),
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
        let after_diff = cache.scene_for(&state) as *const graph::GraphScene;
        assert_eq!(first, after_diff);
        assert_eq!(cache.scene_builds, 1);
    }

    #[test]
    fn byte_paths_and_hunk_headers_render_deterministically() {
        assert_eq!(
            display_path_bytes(b"dir with space/caf\xc3\xa9.txt"),
            "dir with space/caf\u{e9}.txt"
        );
        assert_eq!(display_path_bytes(b"bad\xffname\n"), "bad\\xffname\\n");
        assert_eq!(format_hunk_header(1, 1, 1, 1), "@@ -1 +1 @@");
        assert_eq!(format_hunk_header(0, 0, 1, 3), "@@ -0,0 +1,3 @@");
        assert_eq!(format_hunk_header(15, 6, 15, 6), "@@ -15,6 +15,6 @@");
        assert_eq!(format_mode(0o100644), "100644");
        assert_eq!(format_mode(0o120000), "120000");
    }

    #[test]
    fn narrow_inspector_is_collapsible_and_tree_stays_dominant() {
        let wide = main_layout(900.0, 600.0, 8.0, false);
        match wide {
            MainLayout::Wide {
                history_width,
                inspector_width,
            } => {
                assert!(history_width > inspector_width);
                assert!(inspector_width >= 300.0 && inspector_width <= 400.0);
            }
            other => panic!("expected wide layout, got {other:?}"),
        }

        let narrow = main_layout(600.0, 500.0, 8.0, false);
        match narrow {
            MainLayout::Narrow {
                history_height,
                inspector_height,
            } => {
                assert!(history_height > inspector_height);
                assert!(history_height > 0.0 && inspector_height > 0.0);
            }
            other => panic!("expected narrow layout, got {other:?}"),
        }
        assert_eq!(
            main_layout(600.0, 500.0, 8.0, true),
            MainLayout::NarrowInspectorHidden
        );
        assert_eq!(
            main_layout(520.0, 360.0, 8.0, true),
            MainLayout::NarrowInspectorHidden
        );
        assert!(!HistoryCache::default().inspector_collapsed);
        assert_eq!(
            oversized_message(DiffLimit::OutputBytes { limit: 1024 * 1024 }),
            "Diff unavailable: output exceeds the 1.0 MiB limit."
        );
    }
}
