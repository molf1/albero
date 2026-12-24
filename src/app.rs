use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect};

use crate::git::Branch;
use crate::git::Head;
use crate::history_state::{HistoryState, LoadingState, WorkerRequest, WorkerResponse};
use crate::loader::HistoryLoader;
use crate::ui::{self, UiAction};

pub struct AlberoApp {
    state: HistoryState,
    cache: ui::HistoryCache,
    loader: HistoryLoader,
    receiver: Receiver<WorkerResponse>,
    ctx: egui::Context,
    window_chrome: bool,
    title_dragging: bool,
    screenshot: Option<ScreenshotState>,
    debug_positions: bool,
    config_revision: u64,
    window_idle_texture: Option<WindowIdleTexture>,
    window_idle_capture: Option<WindowIdleCapture>,
    window_idle_pending: Option<(crate::term::IdleKey, Rect)>,
    window_idle_token: u64,
}

struct WindowIdleTexture {
    key: crate::term::IdleKey,
    viewport: Rect,
    texture: egui::TextureHandle,
}

struct WindowIdleImage {
    token: u64,
    image: Arc<egui::ColorImage>,
}

struct WindowIdleCapture {
    token: u64,
    slot: Arc<Mutex<Option<WindowIdleImage>>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ScreenshotZoom {
    Factor(f32),
    Max,
}

struct ScreenshotState {
    path: PathBuf,
    zoom: Option<ScreenshotZoom>,
    focus: Option<String>,
    zoom_applied: bool,
    loaded_at: Option<Instant>,
    requested: bool,
}

fn focus_commit_id(branches: &[Branch], focus: &str) -> Option<String> {
    let focus = focus.trim();
    if focus.is_empty() {
        return None;
    }
    let exact = branches.iter().find(|branch| branch.name == focus);
    let suffix = branches.iter().find(|branch| {
        branch
            .name
            .strip_suffix(focus)
            .is_some_and(|prefix| prefix.ends_with('/'))
    });
    exact.or(suffix).map(|branch| branch.commit.clone())
}

fn save_screenshot(
    path: &std::path::Path,
    image: &egui::ColorImage,
) -> Result<(), Box<dyn std::error::Error>> {
    let width = image.width() as u32;
    let height = image.height() as u32;
    let mut data = Vec::with_capacity(image.pixels().len() * 4);
    for pixel in image.pixels() {
        data.extend_from_slice(&pixel.to_srgba_unmultiplied());
    }
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&data)?;
    writer.finish()?;
    Ok(())
}

fn start_session(
    state: &mut HistoryState,
    directory: Result<PathBuf, std::io::Error>,
) -> Option<WorkerRequest> {
    let directory = directory.ok()?;
    state.start_open(&directory.to_string_lossy())
}

impl AlberoApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new_with_ctx(cc.egui_ctx.clone(), true)
    }

    pub fn new_with_ctx(ctx: egui::Context, window_chrome: bool) -> Self {
        ui::apply_theme(&ctx);
        let (sender, receiver) = mpsc::channel();
        let mut state = HistoryState::new();
        let initial_request = start_session(&mut state, std::env::current_dir());
        let repaint_ctx = ctx.clone();
        let loader = HistoryLoader::new(
            sender,
            move || repaint_ctx.request_repaint(),
            crate::config::config().shape_seed,
        );
        if let Some(request) = initial_request {
            loader.submit(request);
        }
        Self {
            state,
            cache: ui::HistoryCache::default(),
            loader,
            receiver,
            ctx,
            window_chrome,
            title_dragging: false,
            screenshot: None,
            debug_positions: false,
            config_revision: crate::config::revision(),
            window_idle_texture: None,
            window_idle_capture: None,
            window_idle_pending: None,
            window_idle_token: 0,
        }
    }

    pub fn with_screenshot(
        mut self,
        path: PathBuf,
        zoom: Option<ScreenshotZoom>,
        focus: Option<String>,
    ) -> Self {
        self.screenshot = Some(ScreenshotState {
            path,
            zoom,
            focus,
            zoom_applied: false,
            loaded_at: None,
            requested: false,
        });
        self
    }

    pub fn with_debug_positions(mut self, enabled: bool) -> Self {
        self.debug_positions = enabled;
        self
    }

    fn loaded_for_capture(&self) -> bool {
        self.state.repository().is_some()
            && self.state.commit_count() > 0
            && self.state.loading() == LoadingState::Idle
            && !self.state.is_changes_loading()
            && !self.state.is_diff_loading()
    }

    pub(crate) fn headless_ready(&self) -> bool {
        self.loaded_for_capture() && self.cache.layout.is_some()
    }

    pub(crate) fn headless_apply_view(
        &mut self,
        zoom: Option<ScreenshotZoom>,
        focus: Option<String>,
    ) -> bool {
        self.apply_capture_view(zoom, focus)
    }

    fn apply_capture_view(&mut self, zoom: Option<ScreenshotZoom>, focus: Option<String>) -> bool {
        if zoom.is_none() && focus.is_none() {
            return true;
        }
        let head_id = self.state.repository().and_then(|repo| match &repo.head {
            Head::Branch { commit, .. } | Head::Detached { commit } => Some(commit.clone()),
            Head::Unborn { .. } => None,
        });
        let focus_id = focus.as_deref().and_then(|name| {
            let found = self
                .state
                .repository()
                .and_then(|repo| focus_commit_id(&repo.branches, name));
            if found.is_none() {
                eprintln!("albero: focus branch '{name}' not found; using HEAD");
            }
            found
        });
        let target_id = focus_id.or(head_id);
        let target_pos = target_id.and_then(|id| {
            self.cache
                .layout
                .as_ref()
                .and_then(|layout| layout.node(&id))
                .map(|node| node.position)
        });
        let Some(target) = target_pos else {
            return false;
        };
        match zoom {
            Some(ScreenshotZoom::Factor(factor)) => {
                self.cache
                    .canvas
                    .apply_screenshot_zoom(target, Some(factor), false)
            }
            Some(ScreenshotZoom::Max) => {
                self.cache.canvas.apply_screenshot_zoom(target, None, true)
            }
            None => self
                .cache
                .canvas
                .apply_screenshot_zoom(target, Some(1.0), false),
        }
        self.ctx.request_repaint();
        true
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let revision = crate::config::revision();
        if self.config_revision != revision {
            self.config_revision = revision;
            ui::apply_theme(&self.ctx);
        }
        self.drain_responses();
        self.sync_inspector_requests();
        let mut actions = Vec::new();
        let mut viewport = egui::Rect::NOTHING;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ui::background()))
            .show(ui, |ui| {
                viewport = ui.available_rect_before_wrap();
                actions = ui::render(
                    ui,
                    &mut self.state,
                    &mut self.cache,
                    self.window_chrome,
                    self.debug_positions,
                );
            });
        let had_actions = !actions.is_empty();
        self.apply_actions(actions);
        let submitted_inspector = self.sync_inspector_requests();
        if had_actions || submitted_inspector {
            self.ctx.request_repaint();
        }
        if self.window_chrome && !self.cache.tree_only {
            self.window_chrome_ui(ui.ctx(), viewport);
        }
        self.maybe_capture_screenshot();
    }

    fn maybe_capture_screenshot(&mut self) {
        let Some(shot) = self.screenshot.as_ref() else {
            return;
        };
        if shot.requested || !self.loaded_for_capture() {
            return;
        }
        if !shot.zoom_applied {
            let zoom = shot.zoom;
            let focus = shot.focus.clone();
            self.apply_capture_view(zoom, focus);
            if let Some(shot) = self.screenshot.as_mut() {
                shot.zoom_applied = true;
            }
        }
        let Some(shot) = self.screenshot.as_mut() else {
            return;
        };
        if shot.requested {
            return;
        }
        let since = *shot.loaded_at.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_millis(1500) {
            self.ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        shot.requested = true;
        let path = shot.path.clone();
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    if let Err(err) = save_screenshot(&path, &image) {
                        eprintln!(
                            "albero: failed to save screenshot to {}: {err}",
                            path.display()
                        );
                        std::process::exit(1);
                    }
                    std::process::exit(0);
                }),
            ));
        self.ctx.request_repaint();
    }

    fn window_chrome_ui(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        let (press_origin, dragging, pressed) = ctx.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.is_decidedly_dragging(),
                i.pointer.primary_down(),
            )
        });
        let in_title =
            |pos: egui::Pos2| pos.y - viewport.top() < 24.0 && pos.x < viewport.right() - 60.0;
        if let Some(origin) = press_origin
            && dragging
            && in_title(origin)
            && !self.title_dragging
        {
            self.title_dragging = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if !pressed {
            self.title_dragging = false;
        }
        let double_click_title = ctx.input(|i| {
            i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
                && i.pointer.interact_pos().is_some_and(in_title)
        });
        if double_click_title {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        let theme = crate::config::theme();
        let idle = theme.muted;
        let hot_color = theme.text;
        egui::Area::new(egui::Id::unique("albero-window-chrome"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::new(
                viewport.right() - 52.0,
                viewport.top() + 4.0,
            ))
            .constrain(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                ui.horizontal(|ui| {
                    for minimize in [true, false] {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::Vec2::splat(24.0), egui::Sense::click());
                        let hot = response.hovered();
                        let hover = ui.ctx().animate_bool_with_time(
                            egui::Id::unique(("albero-chrome-hover", minimize)),
                            hot,
                            ui::motion_time(ui.ctx(), 0.16),
                        );
                        let color = egui::Color32::from_rgb(
                            (idle.r() as f32 + (hot_color.r() as f32 - idle.r() as f32) * hover)
                                .round() as u8,
                            (idle.g() as f32 + (hot_color.g() as f32 - idle.g() as f32) * hover)
                                .round() as u8,
                            (idle.b() as f32 + (hot_color.b() as f32 - idle.b() as f32) * hover)
                                .round() as u8,
                        );
                        let center = rect.center();
                        if hover > 0.01 {
                            ui.painter().rect_filled(rect.shrink(2.0), 4.0, {
                                let c = theme.text;
                                egui::Color32::from_rgba_unmultiplied(
                                    c.r(),
                                    c.g(),
                                    c.b(),
                                    (hover * 12.0).round() as u8,
                                )
                            });
                        }
                        let grow = 0.94 + 0.10 * hover;
                        let stroke = egui::Stroke::new(1.15 + 0.15 * hover, color);
                        if minimize {
                            ui.painter().line_segment(
                                [
                                    egui::Pos2::new(center.x - 3.8 * grow, center.y + 0.8),
                                    egui::Pos2::new(center.x + 3.8 * grow, center.y + 0.8),
                                ],
                                stroke,
                            );
                        } else {
                            ui.painter().line_segment(
                                [
                                    egui::Pos2::new(center.x - 3.6 * grow, center.y - 3.6 * grow),
                                    egui::Pos2::new(center.x + 3.6 * grow, center.y + 3.6 * grow),
                                ],
                                stroke,
                            );
                            ui.painter().line_segment(
                                [
                                    egui::Pos2::new(center.x + 3.6 * grow, center.y - 3.6 * grow),
                                    egui::Pos2::new(center.x - 3.6 * grow, center.y + 3.6 * grow),
                                ],
                                stroke,
                            );
                        }
                        if hot {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.clicked() {
                            let command = if minimize {
                                egui::ViewportCommand::Minimized(true)
                            } else {
                                egui::ViewportCommand::Close
                            };
                            ui.ctx().send_viewport_cmd(command);
                        }
                    }
                });
            });
    }

    fn spawn(&self, request: Option<WorkerRequest>) {
        if let Some(request) = request {
            self.loader.submit(request);
        }
    }

    fn drain_responses(&mut self) {
        let mut follow_up = None;
        while let Ok(response) = self.receiver.try_recv() {
            if let Some(request) = self.state.apply_response(response) {
                follow_up = Some(request);
            }
        }
        if let Some(request) = follow_up {
            self.spawn(Some(request));
            self.ctx.request_repaint();
        }
    }

    fn apply_actions(&mut self, actions: Vec<UiAction>) {
        if actions.is_empty() {
            return;
        }
        for action in actions {
            let request = match action {
                UiAction::Retry => self.state.retry(),
                UiAction::RetryChanges => self.state.retry_changes(),
                UiAction::RetryDiff => self.state.retry_diff(),
            };
            self.spawn(request);
        }
        self.ctx.request_repaint();
    }

    fn sync_inspector_requests(&mut self) -> bool {
        let mut submitted = false;
        if let Some(request) = self.state.request_selected_commit_details() {
            self.loader.submit(request);
            submitted = true;
        }
        if let Some(request) = self.state.request_selected_changes() {
            self.loader.submit(request);
            submitted = true;
        }
        if let Some(request) = self.state.request_selected_file_diff() {
            self.loader.submit(request);
            submitted = true;
        }
        submitted
    }

    fn idle_key_for(&self, viewport: Rect) -> Option<crate::term::IdleKey> {
        if self.state.loading() != crate::history_state::LoadingState::Idle {
            return None;
        }
        if !self.cache.reveal_ready {
            return None;
        }
        let cfg = crate::config::config();
        if !cfg.scene.motion
            || cfg.scene.stars
            || cfg.scene.comets
            || cfg.scene.lake
            || cfg.scene.rising_sun
        {
            return None;
        }
        let layout = self.cache.layout.as_ref()?;
        layout.bonsai.as_ref()?;
        let camera = &self.cache.canvas.camera;
        let selection = self
            .state
            .selected_commit_id()
            .map(|id| {
                let mut hash = 0xcbf2_9ce4_8422_2325u64;
                for byte in id.bytes() {
                    hash ^= u64::from(byte);
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
                hash
            })
            .unwrap_or(0);
        Some(crate::term::IdleKey {
            generation: self.state.generation(),
            commits: self.state.commit_count(),
            revision: crate::config::revision(),
            camera_x: camera.center.x.to_bits(),
            camera_y: camera.center.y.to_bits(),
            zoom: camera.zoom.to_bits(),
            viewport: [
                viewport.min.x.to_bits(),
                viewport.min.y.to_bits(),
                viewport.max.x.to_bits(),
                viewport.max.y.to_bits(),
            ],
            selection,
        })
    }

    fn window_idle_animating(&self, now: f64) -> bool {
        let cfg = crate::config::config();
        cfg.scene.motion
            && (cfg.scene.idle_animation == crate::config::IdleAnimation::Always
                || now - self.cache.last_activity_at < 2.0)
    }

    fn invalidate_window_idle(&mut self) {
        self.window_idle_texture = None;
        self.window_idle_capture = None;
        self.window_idle_pending = None;
        self.window_idle_token = self.window_idle_token.wrapping_add(1);
        self.cache.render.static_only = false;
    }
}

impl eframe::App for AlberoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ui.input(|input| input.time);
        let focused = ui.input(|input| input.focused);
        let had_events = ui.input(|input| !input.events.is_empty());
        let viewport = ui.available_rect_before_wrap();
        let cfg = crate::config::config();

        if self.window_idle_capture.is_some() || self.window_idle_pending.is_some() {
            let received = self.window_idle_capture.as_ref().and_then(|capture| {
                capture
                    .slot
                    .lock()
                    .ok()
                    .and_then(|mut slot| slot.take())
                    .filter(|received| received.token == capture.token)
                    .map(|received| received.image)
            });
            if let Some(image) = received
                && let Some((key, pending_viewport)) = self.window_idle_pending.take()
            {
                if pending_viewport == viewport {
                    let texture = ctx.load_texture(
                        "albero-idle-static",
                        image.as_ref().clone(),
                        egui::TextureOptions::LINEAR,
                    );
                    self.window_idle_texture = Some(WindowIdleTexture {
                        key,
                        viewport: pending_viewport,
                        texture,
                    });
                }
                self.window_idle_capture = None;
                self.cache.render.static_only = false;
                ctx.request_repaint();
            }
        }
        let idle_animating = self.window_idle_animating(now);
        if had_events || !focused || self.screenshot.is_some() || !idle_animating {
            self.invalidate_window_idle();
        }
        let current_key = if focused && !had_events && self.screenshot.is_none() {
            self.idle_key_for(viewport)
        } else {
            None
        };
        if self
            .window_idle_texture
            .as_ref()
            .is_some_and(|frame| Some(frame.key) != current_key || frame.viewport != viewport)
        {
            self.invalidate_window_idle();
        }
        if let Some((pending_key, pending_viewport)) = self.window_idle_pending
            && (Some(pending_key) != current_key || pending_viewport != viewport)
        {
            self.invalidate_window_idle();
        }
        let fast_idle = self
            .window_idle_texture
            .as_ref()
            .filter(|frame| {
                focused
                    && idle_animating
                    && frame.viewport == viewport
                    && Some(frame.key) == current_key
            })
            .map(|frame| (frame.texture.id(), frame.viewport));
        if let Some((texture_id, frame_viewport)) = fast_idle {
            let painter = ui.painter().with_clip_rect(frame_viewport);
            painter.image(
                texture_id,
                frame_viewport,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            crate::ui::paint_idle_particles(ui, &self.cache, frame_viewport, now as f32);
            let interval = Duration::from_secs_f64(1.0 / f64::from(cfg.scene.idle_fps.max(1)));
            ctx.request_repaint_after(interval);
            return;
        }
        let start_capture = focused
            && !had_events
            && self.screenshot.is_none()
            && idle_animating
            && self.window_idle_texture.is_none()
            && self.window_idle_capture.is_none()
            && self.window_idle_pending.is_none()
            && !self.cache.canvas.is_animating()
            && now - self.cache.last_activity_at >= 1.2
            && current_key.is_some();
        if start_capture {
            self.window_idle_pending = current_key.map(|key| (key, viewport));
            self.cache.render.static_only = true;
        } else if self.window_idle_pending.is_some() {
            self.cache.render.static_only = true;
        }
        self.frame(ui);
        if start_capture {
            let token = self.window_idle_token;
            let slot = Arc::new(Mutex::new(None));
            self.window_idle_capture = Some(WindowIdleCapture {
                token,
                slot: Arc::clone(&slot),
            });
            let cb_ctx = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some(WindowIdleImage { token, image });
                    }
                    cb_ctx.request_repaint();
                }),
            ));
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::background().to_normalized_gamma_f32()
    }
}

impl crate::term::TerminalApp for AlberoApp {
    fn frame(&mut self, ui: &mut egui::Ui) {
        AlberoApp::frame(self, ui);
    }

    fn background(&self) -> [u8; 3] {
        let background = ui::background();
        [background.r(), background.g(), background.b()]
    }

    fn idle_key(&self, viewport: Rect) -> Option<crate::term::IdleKey> {
        self.idle_key_for(viewport)
    }

    fn set_static_only(&mut self, static_only: bool) {
        self.cache.render.static_only = static_only;
    }

    fn paint_idle_particles(&mut self, ui: &mut egui::Ui, viewport: Rect, time: f32) -> bool {
        ui::paint_idle_particles(ui, &self.cache, viewport, time)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::history_state::{LoadingState, WorkerRequestKind};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("albero-{label}-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn create_repository(path: &Path) -> String {
        let repo = gix::init(path).unwrap();
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let time = "100 +0000";
        let author = gix::actor::SignatureRef {
            name: gix::bstr::BStr::new("Author"),
            email: gix::bstr::BStr::new("author@example.com"),
            time,
        };
        let committer = gix::actor::SignatureRef {
            name: gix::bstr::BStr::new("Committer"),
            email: gix::bstr::BStr::new("committer@example.com"),
            time,
        };
        let commit = repo
            .new_commit_as(
                author,
                author,
                "root commit",
                repo.empty_tree().id,
                Vec::<gix::ObjectId>::new(),
            )
            .unwrap();
        let commit_id = commit.id.to_string();
        let full: gix::refs::FullName = "refs/heads/main".try_into().unwrap();
        let edit = gix::refs::transaction::RefEdit::update(
            full,
            commit.id,
            gix::refs::transaction::PreviousValue::Any,
            "",
        );
        repo.edit_references_as(Some(edit), Some(committer))
            .unwrap();
        commit_id
    }

    #[test]
    fn startup_from_valid_repository_root_loads_initial_history() {
        let dir = TempDir::new("app-startup-repo");
        let commit_id = create_repository(&dir.path);
        let expected_path = dir.path.to_string_lossy().into_owned();
        let mut state = HistoryState::new();

        let request = start_session(&mut state, Ok(dir.path.clone())).expect("startup request");
        match &request.kind {
            WorkerRequestKind::First { path } => assert_eq!(path, &expected_path),
            other => panic!("unexpected startup request: {other:?}"),
        }

        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, || {}, 0);
        loader.submit(request);
        let response = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("startup response");
        assert!(state.apply_response(response).is_none());

        assert_eq!(state.loading(), LoadingState::Idle);
        assert_eq!(state.commit_count(), 1);
        assert_eq!(state.selected_commit_id(), Some(commit_id.as_str()));
        let details_request = state
            .request_selected_commit_details()
            .expect("details request");
        loader.submit(details_request);
        let details_response = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("details response");
        assert!(state.apply_response(details_response).is_none());
        assert_eq!(state.selected_commit().unwrap().message, "root commit");
        let repository = state.repository().unwrap();
        assert_eq!(repository.input_path, expected_path);
        assert_eq!(repository.worktree.as_deref(), Some(dir.path.as_path()));
    }

    #[test]
    fn startup_outside_repository_shows_welcome_without_error() {
        let dir = TempDir::new("app-startup-outside");
        let mut state = HistoryState::new();
        let request = start_session(&mut state, Ok(dir.path.clone())).expect("startup request");

        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, || {}, 0);
        loader.submit(request);
        let response = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("startup response");
        assert!(state.apply_response(response).is_none());

        assert!(state.repository().is_none());
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.error().is_none());
        assert!(state.notice().is_none());
        assert_eq!(state.commit_count(), 0);
        assert!(state.selected_commit_id().is_none());
    }

    #[test]
    fn invalid_current_directory_starts_no_session_and_does_not_panic() {
        let mut state = HistoryState::new();
        let error = std::io::Error::new(std::io::ErrorKind::NotFound, "missing cwd");
        assert!(start_session(&mut state, Err(error)).is_none());
        assert!(state.repository().is_none());
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.error().is_none());
        assert_eq!(state.generation(), 0);
    }

    #[test]
    fn screenshot_focus_resolves_local_and_remote_branch_names() {
        let branch = |name: &str, commit: &str| Branch {
            name: name.to_owned(),
            kind: crate::git::BranchKind::Local,
            commit: commit.to_owned(),
        };
        let branches = vec![
            branch("main", "aaa"),
            branch("feature/01", "bbb"),
            branch("origin/feature/02", "ccc"),
        ];
        assert_eq!(
            focus_commit_id(&branches, "feature/01").as_deref(),
            Some("bbb")
        );
        assert_eq!(
            focus_commit_id(&branches, "feature/02").as_deref(),
            Some("ccc")
        );
        assert_eq!(focus_commit_id(&branches, "main").as_deref(), Some("aaa"));
        assert_eq!(focus_commit_id(&branches, ""), None);
        assert_eq!(focus_commit_id(&branches, "missing"), None);
    }
}
