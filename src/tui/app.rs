// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use albero_core::geom::GP;
use albero_core::git::{Branch, Head};
use albero_core::history::loader::HistoryLoader;
use albero_core::history::state::{HistoryState, LoadingState, WorkerResponse};
use albero_core::scale::tree_maturity;
use albero_core::spatial::SpatialGrid;
use albero_core::tree_layout::TreeLayout;
use ratatui::buffer::Buffer;

use super::camera::{self, CanvasState, hit_test_node};
use super::color_depth::ColorDepth;
use super::diff;
use super::hud::{self, HudInput};
use super::input::{Action, Direction};
use super::inspector::{self, Hit, InspectorFocus, InspectorState};
use super::minimap;
use super::tree::{self, CELL_H, CELL_W, CellRect, GlyphGrid, SubjectStore};
use crate::Zoom;
use crate::config;
use crate::geom2d::{Pos2, Rect, Vec2};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppStatus {
    Loading,
    Empty,
    Error(String),
    Ready,
}

pub(crate) struct App {
    state: HistoryState,
    loader: HistoryLoader,
    receiver: Receiver<WorkerResponse>,
    startup_error: Option<String>,
    camera: CanvasState,
    layout_key: Option<(u64, usize, usize)>,
    layout: Option<Arc<TreeLayout>>,
    min_neighbor: Option<f32>,
    normal_spatial: Option<SpatialGrid>,
    normal_indices: Vec<usize>,
    grid: GlyphGrid,
    subjects: SubjectStore,
    zoom: Option<Zoom>,
    focus: Option<String>,
    focus_warning: Option<String>,
    view_generation: Option<u64>,
    tree_only: bool,
    inspector: InspectorState,
    reveal_generation: Option<u64>,
    reveal_started: Option<Instant>,
}

impl App {
    pub(crate) fn new(zoom: Option<Zoom>, focus: Option<String>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let mut state = HistoryState::new();
        let (initial_request, startup_error) = match std::env::current_dir() {
            Ok(directory) => (state.start_open(&directory.to_string_lossy()), None),
            Err(err) => (
                None,
                Some(format!("cannot determine current directory: {err}")),
            ),
        };
        let loader = HistoryLoader::new(sender, || {}, config::config().shape_seed);
        if let Some(request) = initial_request {
            loader.submit(request);
        }
        Self {
            state,
            loader,
            receiver,
            startup_error,
            camera: CanvasState::default(),
            layout_key: None,
            layout: None,
            min_neighbor: None,
            normal_spatial: None,
            normal_indices: Vec::new(),
            grid: GlyphGrid::default(),
            subjects: SubjectStore::default(),
            zoom,
            focus,
            focus_warning: None,
            view_generation: None,
            tree_only: false,
            inspector: InspectorState::default(),
            reveal_generation: None,
            reveal_started: None,
        }
    }

    pub(crate) fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(response) = self.receiver.try_recv() {
            changed = true;
            if let Some(request) = self.state.apply_response(response) {
                self.loader.submit(request);
            }
        }
        changed
    }

    pub(crate) fn sync_requests(&mut self) -> bool {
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

    pub(crate) fn status(&self) -> AppStatus {
        let name = self.state.repository().map(|repo| repo.display_name());
        let commits = self.state.commit_count();
        if self.state.loading() == LoadingState::Initial {
            return AppStatus::Loading;
        }
        if let Some(error) = self.state.error() {
            return AppStatus::Error(error.message.clone());
        }
        if let Some(error) = &self.startup_error {
            return AppStatus::Error(error.clone());
        }
        if name.is_none() {
            return AppStatus::Error("not a git repository".to_owned());
        }
        if commits == 0 {
            AppStatus::Empty
        } else {
            AppStatus::Ready
        }
    }

    pub(crate) fn is_loading(&self) -> bool {
        matches!(self.status(), AppStatus::Loading)
    }

    pub(crate) fn hud_input(&self) -> HudInput {
        let repository = self.state.repository();
        HudInput {
            repo_name: repository.map(|repo| repo.display_name()),
            head: repository.map(|repo| repo.head.clone()),
            loading: self.state.loading(),
            error: self.state.error().cloned(),
            notice: self.state.notice().map(ToOwned::to_owned),
            focus_warning: self.focus_warning.clone(),
            config_warning: config::warning().map(ToOwned::to_owned),
            commit_count: self.state.commit_count(),
            zoom: self.camera.camera.zoom,
            tree_only: self.tree_only,
        }
    }

    pub(crate) fn wait_settled(&mut self, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        loop {
            self.poll();
            match self.status() {
                AppStatus::Loading => {}
                AppStatus::Ready | AppStatus::Empty => return Ok(()),
                AppStatus::Error(message) => return Err(message),
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "timed out after {} seconds waiting for repository",
                    timeout.as_secs()
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn ensure_layout(&mut self) {
        let revision = config::revision() as usize;
        let key = (self.state.generation(), self.state.commit_count(), revision);
        if self.layout_key != Some(key) {
            let reuse_shared = self
                .layout_key
                .is_none_or(|(_, _, previous_revision)| previous_revision == revision);
            let layout = reuse_shared
                .then(|| self.state.layout_shared().cloned())
                .flatten()
                .or_else(|| {
                    let history = self.state.history()?;
                    let repository = self.state.repository()?;
                    Some(Arc::new(TreeLayout::build_from_repository(
                        repository,
                        history,
                        config::config().shape_seed,
                    )))
                });
            self.min_neighbor = layout.as_ref().and_then(|layout| {
                let points: Vec<_> = layout.nodes.iter().map(|node| node.position).collect();
                camera::min_neighbor_distance(&points)
            });
            let (normal_spatial, normal_indices) = layout
                .as_deref()
                .map(|layout| {
                    let mut points = Vec::new();
                    let mut times = Vec::new();
                    let mut branches = Vec::new();
                    let mut indices = Vec::new();
                    let history = self.state.history();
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
        }
    }

    pub(crate) fn prepare_view(&mut self, viewport: Rect) {
        self.poll();
        self.ensure_layout();
        let generation = self.state.generation();
        if self.layout.is_some() && self.reveal_generation != Some(generation) {
            self.reveal_generation = Some(generation);
            self.reveal_started = Some(Instant::now());
        }
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let commits = self.state.commit_count();
        let selected_position = self
            .state
            .selected_commit_id()
            .and_then(|id| layout.node(id))
            .map(|node| node.position);
        self.camera.ensure_initialized(
            generation,
            commits,
            &layout.bounds,
            viewport,
            selected_position,
            tree_maturity(commits),
            self.min_neighbor,
        );
        if self.state.loading() != LoadingState::Idle || self.view_generation == Some(generation) {
            return;
        }
        if self.zoom.is_some() || self.focus.is_some() {
            let focus_id = match self.focus.clone() {
                Some(name) => {
                    let found = self
                        .state
                        .repository()
                        .and_then(|repo| focus_commit_id(&repo.branches, &name));
                    if found.is_none() {
                        self.focus_warning =
                            Some(format!("focus branch '{name}' not found; using HEAD"));
                    }
                    found
                }
                None => None,
            };
            let head_id = self.state.repository().and_then(|repo| match &repo.head {
                Head::Branch { commit, .. } | Head::Detached { commit } => Some(commit.clone()),
                Head::Unborn { .. } => None,
            });
            let target = focus_id
                .or(head_id)
                .as_deref()
                .and_then(|id| layout.node(id))
                .map(|node| node.position);
            if let Some(target) = target {
                match self.zoom {
                    Some(Zoom::Factor(factor)) => {
                        self.camera.apply_view_zoom(target, Some(factor), false)
                    }
                    Some(Zoom::Max) => self.camera.apply_view_zoom(target, None, true),
                    None => self.camera.apply_view_zoom(target, Some(1.0), false),
                }
            }
        }
        self.view_generation = Some(generation);
    }

    pub(crate) fn has_tree(&self) -> bool {
        self.layout.is_some()
    }

    pub(crate) fn finish_reveal(&mut self) {
        self.reveal_started = Some(Instant::now() - Duration::from_secs(1));
    }

    fn reveal_progress(&self) -> f32 {
        if !config::config().scene.motion {
            return 1.0;
        }
        let Some(started) = self.reveal_started else {
            return 1.0;
        };
        (started.elapsed().as_secs_f32() / 0.65).clamp(0.0, 1.0)
    }

    pub(crate) fn paint_tree(
        &mut self,
        buf: &mut Buffer,
        viewport: Rect,
        depth: ColorDepth,
        reserved: &[CellRect],
        time: f32,
    ) {
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let camera = self.camera.camera;
        let initial_zoom = self.camera.initial_zoom();
        let generation = self.state.generation();
        let repo_path = self
            .state
            .repository()
            .map(|repo| repo.input_path.clone())
            .unwrap_or_default();
        let selected_id = self.state.selected_commit_id().map(ToOwned::to_owned);
        let head_id = self.state.repository().and_then(|repo| match &repo.head {
            Head::Branch { commit, .. } | Head::Detached { commit } => Some(commit.clone()),
            Head::Unborn { .. } => None,
        });
        let ctx = tree::TreePaint {
            layout: &layout,
            camera: &camera,
            initial_zoom,
            viewport,
            generation,
            repo_path: repo_path.as_str(),
            selected_id: selected_id.as_deref(),
            head_id: head_id.as_deref(),
            normal_spatial: self.normal_spatial.as_ref(),
            normal_indices: &self.normal_indices,
            tree_only: self.tree_only,
            reveal: self.reveal_progress(),
            time,
            reduced: !config::config().scene.motion,
            reserved,
        };
        tree::paint(buf, &mut self.grid, &mut self.subjects, &ctx, depth);
    }

    pub(crate) fn handle_action(&mut self, action: Action, viewport: Rect) -> bool {
        match action {
            Action::Quit => false,
            Action::Inspector => self.handle_inspector_enter(),
            Action::FocusPanel => self.cycle_focus(),
            Action::Pan(direction) => {
                if self.inspector.open && self.inspector.focus != InspectorFocus::Canvas {
                    self.panel_direction(direction)
                } else {
                    let delta = match direction {
                        Direction::Left => Vec2::new(CELL_W * 2.0, 0.0),
                        Direction::Right => Vec2::new(-CELL_W * 2.0, 0.0),
                        Direction::Up => Vec2::new(0.0, CELL_H * 2.0),
                        Direction::Down => Vec2::new(0.0, -CELL_H * 2.0),
                    };
                    let before = self.camera.camera;
                    self.camera.pan_screen(delta);
                    self.camera.camera != before
                }
            }
            Action::PanCells { dx, dy } => {
                if dx == 0 && dy == 0 {
                    return false;
                }
                let before = self.camera.camera;
                let delta = Vec2::new(dx as f32 * CELL_W, dy as f32 * CELL_H);
                self.camera.pan_screen(delta);
                self.camera.camera != before
            }
            Action::ZoomIn => self.zoom_at(viewport.center(), viewport, 1.25),
            Action::ZoomOut => self.zoom_at(viewport.center(), viewport, 1.0 / 1.25),
            Action::ZoomAt { col, row, factor } => {
                if self.inspector.open
                    && let Some((commit_rect, diff_rect)) = self.inspector_rects(viewport)
                {
                    let col = i32::from(col);
                    let row = i32::from(row);
                    if commit_rect.contains(col, row) || diff_rect.contains(col, row) {
                        return self.scroll_inspector(
                            commit_rect,
                            diff_rect,
                            col,
                            row,
                            factor > 1.0,
                        );
                    }
                }
                let anchor = Pos2::new(
                    viewport.left() + (f32::from(col) + 0.5) * CELL_W,
                    viewport.top() + (f32::from(row) + 0.5) * CELL_H,
                );
                self.zoom_at(anchor, viewport, factor)
            }
            Action::ResetView => self.retry_or_reset(viewport),
            Action::Home => {
                if self.inspector.open && self.inspector.focus != InspectorFocus::Canvas {
                    self.panel_home()
                } else {
                    self.reset_view(viewport)
                }
            }
            Action::End => {
                if self.inspector.open && self.inspector.focus != InspectorFocus::Canvas {
                    self.panel_end()
                } else {
                    false
                }
            }
            Action::PageUp => self.panel_page(-1),
            Action::PageDown => self.panel_page(1),
            Action::NextCommit => self.step_selection(1),
            Action::PrevCommit => self.step_selection(-1),
            Action::SelectParent(index) => self.select_parent_index(index),
            Action::Deselect => self.go_back(),
            Action::ToggleTreeOnly => {
                self.tree_only = !self.tree_only;
                true
            }
            Action::Click { col, row } => self.click_at(viewport, col, row),
        }
    }

    fn retry_or_reset(&mut self, viewport: Rect) -> bool {
        if self.inspector.open {
            if self.state.changes_error().is_some()
                && let Some(request) = self.state.retry_changes()
            {
                self.loader.submit(request);
                return true;
            }
            if self.state.diff_error().is_some()
                && let Some(request) = self.state.retry_diff()
            {
                self.loader.submit(request);
                return true;
            }
        }
        if self.state.error().is_some() {
            if let Some(request) = self.state.retry() {
                self.loader.submit(request);
                return true;
            }
            return false;
        }
        self.reset_view(viewport)
    }

    fn reset_view(&mut self, viewport: Rect) -> bool {
        let before = self.camera.camera;
        self.camera.reset_to_initial(viewport);
        self.camera.camera != before
    }

    fn go_back(&mut self) -> bool {
        if self.inspector.open {
            if self.inspector.focus == InspectorFocus::Diff {
                self.inspector.focus = InspectorFocus::Files;
            } else {
                self.inspector.close();
            }
            return true;
        }
        if self.state.clear_selection() {
            true
        } else if self.state.notice().is_some() {
            self.state.dismiss_notice();
            true
        } else {
            false
        }
    }

    fn cycle_focus(&mut self) -> bool {
        if !self.inspector.open {
            return false;
        }
        self.inspector.focus = match self.inspector.focus {
            InspectorFocus::Canvas => InspectorFocus::Files,
            InspectorFocus::Files => InspectorFocus::Diff,
            InspectorFocus::Diff => InspectorFocus::Canvas,
        };
        true
    }

    fn handle_inspector_enter(&mut self) -> bool {
        if !self.inspector.open {
            self.inspector.open_files();
            return true;
        }
        match self.inspector.focus {
            InspectorFocus::Files => {
                if self.state.selected_file_path().is_none() && !self.select_file_index(0) {
                    return false;
                }
                self.inspector.focus = InspectorFocus::Diff;
                self.inspector.diff_scroll = 0;
                self.inspector.diff_h_scroll = 0;
                true
            }
            InspectorFocus::Diff => {
                self.inspector.focus = InspectorFocus::Files;
                true
            }
            InspectorFocus::Canvas => {
                self.inspector.open_files();
                true
            }
        }
    }

    fn selected_file_index(&self) -> Option<usize> {
        let path = self.state.selected_file_path()?;
        let changes = self.state.changes()?;
        changes.files.iter().position(|file| file.path == path)
    }

    fn select_file_index(&mut self, index: usize) -> bool {
        let Some(changes) = self.state.changes() else {
            return false;
        };
        let Some(file) = changes.files.get(index) else {
            return false;
        };
        let path = file.path.clone();
        let already = self.state.selected_file_path() == Some(path.as_slice());
        if already {
            return false;
        }
        if self.state.select_file(&path) {
            self.inspector.diff_scroll = 0;
            self.inspector.diff_h_scroll = 0;
            self.inspector.reveal_file = true;
            true
        } else {
            false
        }
    }

    fn move_file_selection(&mut self, delta: i32) -> bool {
        let Some(changes) = self.state.changes() else {
            return false;
        };
        let len = changes.files.len() as i32;
        if len == 0 {
            return self.scroll_commit(delta);
        }
        let current = self.selected_file_index();
        let next = match current {
            Some(index) => (index as i32 + delta).clamp(0, len - 1),
            None if delta >= 0 => 0,
            None => len - 1,
        };
        if current == Some(next as usize) {
            return self.scroll_commit(delta);
        }
        self.select_file_index(next as usize)
    }

    fn scroll_commit(&mut self, delta: i32) -> bool {
        let lines = inspector::build_commit_lines(&self.state, self.inspector.commit_width.max(1));
        let height = self.inspector.files_height.max(1);
        let max_scroll = (lines.len() as i32 - height).max(0);
        let before = self.inspector.commit_scroll;
        self.inspector.commit_scroll = (self.inspector.commit_scroll + delta).clamp(0, max_scroll);
        self.inspector.commit_scroll != before
    }

    fn commit_max_scroll(&self) -> i32 {
        let lines = inspector::build_commit_lines(&self.state, self.inspector.commit_width.max(1));
        let height = self.inspector.files_height.max(1);
        (lines.len() as i32 - height).max(0)
    }

    fn select_parent_index(&mut self, index: usize) -> bool {
        let Some(commit) = self.state.selected_commit() else {
            return false;
        };
        if index >= commit.parent_ids.len() {
            return false;
        }
        if self.state.selected_parent_index() == Some(index) {
            return false;
        }
        if self.state.select_parent(index) {
            self.inspector.commit_scroll = 0;
            self.inspector.diff_scroll = 0;
            self.inspector.diff_h_scroll = 0;
            self.inspector.reveal_file = true;
            true
        } else {
            false
        }
    }

    fn panel_direction(&mut self, direction: Direction) -> bool {
        match self.inspector.focus {
            InspectorFocus::Files => match direction {
                Direction::Up => self.move_file_selection(-1),
                Direction::Down => self.move_file_selection(1),
                Direction::Left | Direction::Right => {
                    let Some(commit) = self.state.selected_commit() else {
                        return false;
                    };
                    if commit.parent_ids.len() <= 1 {
                        return false;
                    }
                    let current = self.state.selected_parent_index().unwrap_or(0) as i32;
                    let len = commit.parent_ids.len() as i32;
                    let next = if direction == Direction::Left {
                        (current - 1).rem_euclid(len)
                    } else {
                        (current + 1).rem_euclid(len)
                    };
                    self.select_parent_index(next as usize)
                }
            },
            InspectorFocus::Diff => match direction {
                Direction::Up => self.scroll_diff(-1),
                Direction::Down => self.scroll_diff(1),
                Direction::Left => {
                    let before = self.inspector.diff_h_scroll;
                    self.inspector.diff_h_scroll = (self.inspector.diff_h_scroll - 4).max(0);
                    self.inspector.diff_h_scroll != before
                }
                Direction::Right => {
                    self.inspector.diff_h_scroll += 4;
                    true
                }
            },
            InspectorFocus::Canvas => false,
        }
    }

    fn scroll_diff(&mut self, delta: i32) -> bool {
        let total = self
            .state
            .diff()
            .map(diff::total_rows)
            .unwrap_or(self.inspector.diff_total_rows);
        let max_scroll = (total - self.inspector.diff_height).max(0);
        let before = self.inspector.diff_scroll;
        self.inspector.diff_scroll = (self.inspector.diff_scroll + delta).clamp(0, max_scroll);
        self.inspector.diff_scroll != before
    }

    fn panel_home(&mut self) -> bool {
        match self.inspector.focus {
            InspectorFocus::Files => {
                let before = self.inspector.commit_scroll;
                self.inspector.commit_scroll = 0;
                before != 0
            }
            InspectorFocus::Diff => {
                let before = self.inspector.diff_scroll;
                self.inspector.diff_scroll = 0;
                before != 0
            }
            InspectorFocus::Canvas => false,
        }
    }

    fn panel_end(&mut self) -> bool {
        match self.inspector.focus {
            InspectorFocus::Files => {
                let max_scroll = self.commit_max_scroll();
                let before = self.inspector.commit_scroll;
                self.inspector.commit_scroll = max_scroll;
                before != max_scroll
            }
            InspectorFocus::Diff => {
                let total = self
                    .state
                    .diff()
                    .map(diff::total_rows)
                    .unwrap_or(self.inspector.diff_total_rows);
                let max_scroll = (total - self.inspector.diff_height).max(0);
                let before = self.inspector.diff_scroll;
                self.inspector.diff_scroll = max_scroll;
                before != max_scroll
            }
            InspectorFocus::Canvas => false,
        }
    }

    fn panel_page(&mut self, direction: i32) -> bool {
        match self.inspector.focus {
            InspectorFocus::Files => {
                let page = self.inspector.files_height.max(1);
                self.scroll_commit(direction * page)
            }
            InspectorFocus::Diff => {
                let page = self.inspector.diff_height.max(1);
                self.scroll_diff(direction * page)
            }
            InspectorFocus::Canvas => false,
        }
    }

    fn scroll_inspector(
        &mut self,
        commit_rect: CellRect,
        diff_rect: CellRect,
        col: i32,
        row: i32,
        up: bool,
    ) -> bool {
        if commit_rect.contains(col, row) {
            let delta = if up { -3 } else { 3 };
            return self.scroll_commit(delta);
        }
        if diff_rect.contains(col, row) {
            let delta = if up { -3 } else { 3 };
            return self.scroll_diff(delta);
        }
        false
    }

    fn inspector_rects(&self, viewport: Rect) -> Option<(CellRect, CellRect)> {
        if !self.inspector.open {
            return None;
        }
        let area = viewport_cells(viewport);
        let selected_screen_x = self
            .layout
            .as_ref()
            .zip(self.state.selected_commit_id())
            .and_then(|(layout, id)| layout.node(id))
            .map(|node| {
                self.camera
                    .camera
                    .world_to_screen(node.position, viewport)
                    .x
            });
        let base = inspector::panel_rect(area, viewport.width(), selected_screen_x);
        let (_, diff_rect) = inspector::split_rects(base);
        let inner = inspector::inner_rect(diff_rect);
        let needed_width = if inner.w > 0 && inner.h > 0 {
            diff::visible_content_width(&self.state, self.inspector.diff_scroll, inner.h)
        } else {
            0
        };
        Some(inspector::layout_rects(
            area,
            viewport.width(),
            selected_screen_x,
            needed_width,
        ))
    }

    pub(crate) fn inspector_reserved(
        &self,
        area: CellRect,
        viewport: Rect,
    ) -> Option<(CellRect, CellRect)> {
        if self.tree_only {
            return None;
        }
        self.inspector_rects(viewport).map(|(commit, diff)| {
            let offset = |rect: CellRect| {
                CellRect::new(
                    area.x + rect.x,
                    area.y + rect.y,
                    rect.w.min(area.w),
                    rect.h.min(area.h),
                )
            };
            (offset(commit), offset(diff))
        })
    }

    pub(crate) fn paint_inspector(
        &mut self,
        buf: &mut Buffer,
        area: CellRect,
        viewport: Rect,
        depth: ColorDepth,
    ) {
        if !self.inspector.open || self.tree_only {
            return;
        }
        let Some((commit, diff)) = self.inspector_reserved(area, viewport) else {
            return;
        };
        inspector::draw(buf, commit, diff, &self.state, &mut self.inspector, depth);
    }

    pub(crate) fn minimap_rect(
        &self,
        area: CellRect,
        hud_reserved: &[CellRect],
        inspector: Option<(CellRect, CellRect)>,
    ) -> Option<CellRect> {
        if self.tree_only {
            return None;
        }
        let cfg = config::config();
        if !cfg.minimap {
            return None;
        }
        self.layout.as_ref()?.bonsai.as_ref()?;
        let rel_zoom = self.camera.camera.zoom / self.camera.initial_zoom().max(1e-6);
        if !minimap::should_show(rel_zoom) {
            return None;
        }
        let mut exclusions = hud_reserved.to_vec();
        if let Some((commit, diff)) = inspector {
            exclusions.push(commit);
            exclusions.push(diff);
        }
        let rect = minimap::layout_rect(area, &exclusions, cfg.minimap_corner);
        (rect.w > 0 && rect.h > 0).then_some(rect)
    }

    pub(crate) fn paint_minimap(
        &self,
        buf: &mut Buffer,
        viewport: Rect,
        rect: CellRect,
        depth: ColorDepth,
    ) {
        let Some(scene) = self
            .layout
            .as_ref()
            .and_then(|layout| layout.bonsai.as_ref())
        else {
            return;
        };
        minimap::paint(buf, scene, &self.camera.camera, viewport, rect, depth);
    }

    fn zoom_at(&mut self, anchor: Pos2, viewport: Rect, factor: f32) -> bool {
        let before = self.camera.camera;
        self.camera.zoom_around(anchor, viewport, factor);
        self.camera.camera != before
    }

    fn step_selection(&mut self, direction: i32) -> bool {
        let Some(layout) = self.layout.clone() else {
            return false;
        };
        if layout.nodes.is_empty() {
            return false;
        }
        let current = self
            .state
            .selected_commit_id()
            .and_then(|id| layout.nodes.iter().position(|node| node.commit_id == id));
        let len = layout.nodes.len() as i32;
        let next = match current {
            Some(index) => (index as i32 + direction).rem_euclid(len) as usize,
            None if direction >= 0 => 0,
            None => (len - 1) as usize,
        };
        let node = &layout.nodes[next];
        if self.state.selected_commit_id() == Some(node.commit_id.as_str()) {
            return false;
        }
        let changed = self.state.select_commit(&node.commit_id);
        if changed {
            self.camera.focus_on(node.position);
            self.inspector.commit_scroll = 0;
            self.inspector.diff_scroll = 0;
            self.inspector.diff_h_scroll = 0;
            if self.inspector.open {
                self.inspector.focus = InspectorFocus::Files;
                self.inspector.reveal_file = true;
            }
        }
        changed
    }

    fn click_at(&mut self, viewport: Rect, col: u16, row: u16) -> bool {
        if self.inspector.open
            && let Some((commit_rect, diff_rect)) = self.inspector_rects(viewport)
        {
            let col = i32::from(col);
            let row = i32::from(row);
            if commit_rect.contains(col, row) || diff_rect.contains(col, row) {
                return self.click_inspector(commit_rect, diff_rect, col, row);
            }
        }
        let area = viewport_cells(viewport);
        let hud = hud::layout(area, &self.hud_input());
        let inspector_rect = self.inspector_reserved(area, viewport);
        if let Some(rect) = self.minimap_rect(area, &hud.reserved, inspector_rect)
            && rect.contains(i32::from(col), i32::from(row))
        {
            let Some(scene) = self
                .layout
                .as_ref()
                .and_then(|layout| layout.bonsai.as_ref())
            else {
                return false;
            };
            let pointer = Pos2::new(
                viewport.left() + (f32::from(col) + 0.5) * CELL_W,
                viewport.top() + (f32::from(row) + 0.5) * CELL_H,
            );
            if let Some(world) = minimap::click_to_world(scene, rect, pointer) {
                self.camera.focus_on(world);
                return true;
            }
            return false;
        }
        let Some(layout) = self.layout.clone() else {
            return false;
        };
        let point = Pos2::new(
            viewport.left() + (f32::from(col) + 0.5) * CELL_W,
            viewport.top() + (f32::from(row) + 0.5) * CELL_H,
        );
        let hit = hit_test_node(&layout, &self.camera.camera, viewport, point)
            .map(|node| node.commit_id.clone());
        match hit {
            Some(id) => {
                let changed = self.state.selected_commit_id() != Some(id.as_str());
                if changed {
                    self.state.select_commit(&id);
                }
                let opened = !self.inspector.open;
                if changed || opened {
                    self.inspector.open_files();
                }
                changed || opened
            }
            None => {
                let cleared = self.state.clear_selection();
                let closed = self.inspector.open;
                if closed {
                    self.inspector.close();
                }
                cleared || closed
            }
        }
    }

    fn click_inspector(
        &mut self,
        commit_rect: CellRect,
        diff_rect: CellRect,
        col: i32,
        row: i32,
    ) -> bool {
        if commit_rect.contains(col, row) {
            let hit = inspector::hit_at_commit_row(&self.state, &self.inspector, commit_rect, row);
            match hit {
                Hit::File(index) => {
                    let changed = self.select_file_index(index);
                    let focus_changed = self.inspector.focus != InspectorFocus::Files;
                    self.inspector.focus = InspectorFocus::Files;
                    changed || focus_changed
                }
                Hit::Parent(index) => {
                    let changed = self.select_parent_index(index);
                    let focus_changed = self.inspector.focus != InspectorFocus::Files;
                    self.inspector.focus = InspectorFocus::Files;
                    changed || focus_changed
                }
                Hit::RetryChanges => {
                    if let Some(request) = self.state.retry_changes() {
                        self.loader.submit(request);
                        true
                    } else {
                        false
                    }
                }
                Hit::None => {
                    let focus_changed = self.inspector.focus != InspectorFocus::Files;
                    self.inspector.focus = InspectorFocus::Files;
                    focus_changed
                }
            }
        } else if diff_rect.contains(col, row) {
            let inner = inspector::inner_rect(diff_rect);
            if self.state.diff_error().is_some()
                && inner.contains(col, row)
                && row == inner.y
                && let Some(request) = self.state.retry_diff()
            {
                self.loader.submit(request);
                return true;
            }
            let focus_changed = self.inspector.focus != InspectorFocus::Diff;
            self.inspector.focus = InspectorFocus::Diff;
            focus_changed
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(crate) fn camera_zoom(&self) -> f32 {
        self.camera.camera.zoom
    }

    #[cfg(test)]
    pub(crate) fn new_test() -> Self {
        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, || {}, 0);
        Self {
            state: HistoryState::new(),
            loader,
            receiver,
            startup_error: None,
            camera: CanvasState::default(),
            layout_key: None,
            layout: None,
            min_neighbor: None,
            normal_spatial: None,
            normal_indices: Vec::new(),
            grid: GlyphGrid::default(),
            subjects: SubjectStore::default(),
            zoom: None,
            focus: None,
            focus_warning: None,
            view_generation: None,
            tree_only: false,
            inspector: InspectorState::default(),
            reveal_generation: None,
            reveal_started: None,
        }
    }
}

fn viewport_cells(viewport: Rect) -> CellRect {
    let cols = (viewport.width() / CELL_W).round() as i32;
    let rows = (viewport.height() / CELL_H).round() as i32;
    CellRect::new(0, 0, cols, rows)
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use albero_core::git::{
        Branch, BranchKind, ChangedFile, Commit, CommitChanges, CompactCommit, DiffComparison,
        FileChangeKind, FullHistory, Head,
    };
    use albero_core::history::state::{
        HistoryPayload, LoadOutcome, RepositoryInfo, WorkerRequest, WorkerResponse,
    };
    use albero_core::tree_layout::TreeLayout;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::tui::input;

    fn hex_id(byte: u8) -> String {
        std::iter::repeat_n(format!("{byte:02x}"), 20).collect()
    }

    fn apply(state: &mut HistoryState, request: WorkerRequest, outcome: LoadOutcome) {
        let response = WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome,
        };
        assert!(state.apply_response(response).is_none());
    }

    fn synthetic_state(message_subject: &str) -> (HistoryState, String, String) {
        let m = hex_id(0xaa);
        let p = hex_id(0xbb);
        let history = FullHistory {
            commits: vec![
                CompactCommit {
                    id: gix::ObjectId::from_hex(m.as_bytes()).unwrap(),
                    time: 300,
                    author: 0,
                    first_parent: 0,
                    parent_count: 1,
                },
                CompactCommit {
                    id: gix::ObjectId::from_hex(p.as_bytes()).unwrap(),
                    time: 200,
                    author: 0,
                    first_parent: 0,
                    parent_count: 0,
                },
            ],
            parents: vec![1],
            authors: vec!["Alice <alice@example.com>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        let repository = RepositoryInfo {
            input_path: "repo".to_owned(),
            worktree: Some(PathBuf::from("repo")),
            git_dir: PathBuf::from("repo/.git"),
            is_bare: false,
            head: Head::Branch {
                name: "main".to_owned(),
                commit: m.clone(),
            },
            branches: vec![Branch {
                name: "main".to_owned(),
                kind: BranchKind::Local,
                commit: m.clone(),
            }],
            tags: Vec::new(),
        };
        let layout = TreeLayout::build_from_repository(&repository, &history, 0);
        let payload = HistoryPayload {
            repository,
            history,
            layout: Some(layout),
        };
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        apply(&mut state, request, LoadOutcome::First(Ok(payload)));
        fill_inspector(&mut state, &m, &p, message_subject);
        (state, m, p)
    }

    fn fill_inspector(state: &mut HistoryState, m: &str, p: &str, subject: &str) {
        let details = state.request_selected_commit_details().unwrap();
        apply(
            state,
            details,
            LoadOutcome::CommitDetails(Ok(Commit {
                id: m.to_owned(),
                author_name: "Alice".to_owned(),
                author_email: "alice@example.com".to_owned(),
                author_timestamp: 100,
                committer_name: "Alice".to_owned(),
                committer_email: "alice@example.com".to_owned(),
                timestamp: 200,
                message: format!(
                    "{subject}\n{}",
                    (0..60)
                        .map(|i| format!("body {i}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                parent_ids: vec![p.to_owned()],
            })),
        );
        let changes = state.request_selected_changes().unwrap();
        apply(
            state,
            changes,
            LoadOutcome::CommitChanges(Ok(CommitChanges {
                commit_id: m.to_owned(),
                comparison: DiffComparison::Parent {
                    index: 0,
                    parent_id: p.to_owned(),
                },
                files: vec![
                    ChangedFile {
                        path: b"a.txt".to_vec(),
                        change_kind: FileChangeKind::Modified,
                        old_mode: Some(0o100644),
                        new_mode: Some(0o100644),
                        old_oid: None,
                        new_oid: None,
                        old_size: Some(1),
                        new_size: Some(2),
                    },
                    ChangedFile {
                        path: b"b.txt".to_vec(),
                        change_kind: FileChangeKind::Added,
                        old_mode: None,
                        new_mode: Some(0o100644),
                        old_oid: None,
                        new_oid: None,
                        old_size: None,
                        new_size: Some(3),
                    },
                ],
                total_files: 2,
                truncated: false,
            })),
        );
    }

    fn viewport_80x24() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0 * CELL_W, 24.0 * CELL_H))
    }

    fn press(app: &mut App, viewport: Rect, code: KeyCode) -> bool {
        let action = input::key_action(KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
        app.handle_action(action, viewport)
    }

    fn draw_inspector(app: &mut App, viewport: Rect) {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 80, 24));
        let area = CellRect::from_buffer(&buf);
        app.paint_inspector(&mut buf, area, viewport, ColorDepth::Rgb);
    }

    fn buffer_text(buf: &Buffer) -> String {
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn keyboard_only_flow_opens_selects_file_diff_and_backs_out() {
        let (state, _m, _p) = synthetic_state("subject");
        let mut app = App::new_test();
        app.state = state;
        let viewport = viewport_80x24();
        app.prepare_view(viewport);

        // Commit selection with the existing keyboard shortcut, then inspect.
        assert!(press(&mut app, viewport, KeyCode::Char('p')));
        assert_eq!(app.state.selected_commit_id(), Some(hex_id(0xbb).as_str()));
        assert!(press(&mut app, viewport, KeyCode::Char('n')));
        assert_eq!(app.state.selected_commit_id(), Some(hex_id(0xaa).as_str()));
        let m = hex_id(0xaa);
        let p = hex_id(0xbb);
        fill_inspector(&mut app.state, &m, &p, "subject");

        assert!(press(&mut app, viewport, KeyCode::Enter));
        assert!(app.inspector.open);
        assert_eq!(app.inspector.focus, InspectorFocus::Files);
        assert_eq!(app.state.selected_file_path(), None);

        assert!(press(&mut app, viewport, KeyCode::Down));
        assert_eq!(app.state.selected_file_path(), Some(b"a.txt".as_slice()));

        assert!(press(&mut app, viewport, KeyCode::Enter));
        assert_eq!(app.inspector.focus, InspectorFocus::Diff);

        assert!(press(&mut app, viewport, KeyCode::Esc));
        assert!(app.inspector.open);
        assert_eq!(app.inspector.focus, InspectorFocus::Files);

        assert!(press(&mut app, viewport, KeyCode::Esc));
        assert!(!app.inspector.open);
        assert_eq!(app.inspector.focus, InspectorFocus::Canvas);
    }

    #[test]
    fn focused_panel_consumes_navigation_and_scroll_keys() {
        let (state, _m, _p) = synthetic_state("subject");
        let mut app = App::new_test();
        app.state = state;
        let viewport = viewport_80x24();
        assert!(press(&mut app, viewport, KeyCode::Enter));
        draw_inspector(&mut app, viewport);
        assert!(app.inspector.files_height > 0);
        assert!(app.inspector.commit_width > 0);

        assert!(press(&mut app, viewport, KeyCode::Tab));
        assert_eq!(app.inspector.focus, InspectorFocus::Diff);
        assert!(press(&mut app, viewport, KeyCode::Tab));
        assert_eq!(app.inspector.focus, InspectorFocus::Canvas);
        assert!(press(&mut app, viewport, KeyCode::Tab));
        assert_eq!(app.inspector.focus, InspectorFocus::Files);

        assert!(press(&mut app, viewport, KeyCode::PageDown));
        assert!(app.inspector.commit_scroll > 0);
        assert!(press(&mut app, viewport, KeyCode::Home));
        assert_eq!(app.inspector.commit_scroll, 0);
        assert!(press(&mut app, viewport, KeyCode::End));
        assert!(app.inspector.commit_scroll > 0);
        assert!(press(&mut app, viewport, KeyCode::PageUp));
        assert!(app.inspector.commit_scroll >= 0);

        assert_eq!(app.state.selected_file_path(), None);
        assert!(press(&mut app, viewport, KeyCode::Down));
        assert_eq!(app.state.selected_file_path(), Some(b"a.txt".as_slice()));
        assert!(press(&mut app, viewport, KeyCode::Up));
        assert_eq!(app.state.selected_file_path(), Some(b"a.txt".as_slice()));

        assert!(press(&mut app, viewport, KeyCode::Tab));
        assert_eq!(app.inspector.focus, InspectorFocus::Diff);
        app.inspector.diff_height = 10;
        app.inspector.diff_total_rows = 100;
        app.inspector.diff_scroll = 0;
        // With no loaded diff the estimated total row count drives scrolling.
        assert!(press(&mut app, viewport, KeyCode::Char('j')));
        assert_eq!(app.inspector.diff_scroll, 1);
        assert!(press(&mut app, viewport, KeyCode::PageDown));
        assert_eq!(app.inspector.diff_scroll, 11);
        assert!(press(&mut app, viewport, KeyCode::End));
        assert_eq!(app.inspector.diff_scroll, 90);
        assert!(press(&mut app, viewport, KeyCode::Home));
        assert_eq!(app.inspector.diff_scroll, 0);
        assert!(press(&mut app, viewport, KeyCode::Char('l')));
        assert_eq!(app.inspector.diff_h_scroll, 4);
        assert!(press(&mut app, viewport, KeyCode::Char('h')));
        assert_eq!(app.inspector.diff_h_scroll, 0);
    }

    #[test]
    fn mouse_wheel_scrolls_panel_under_cursor_and_click_selects_row() {
        let (state, _m, _p) = synthetic_state("subject");
        let mut app = App::new_test();
        app.state = state;
        let viewport = viewport_80x24();
        assert!(press(&mut app, viewport, KeyCode::Enter));
        draw_inspector(&mut app, viewport);
        let (commit_rect, diff_rect) = app.inspector_rects(viewport).unwrap();
        let before_zoom = app.camera_zoom();
        assert!(app.handle_action(
            Action::ZoomAt {
                col: (commit_rect.x + 2) as u16,
                row: (commit_rect.y + 2) as u16,
                factor: 0.8,
            },
            viewport
        ));
        assert_eq!(app.inspector.commit_scroll, 3);
        assert_eq!(app.camera_zoom(), before_zoom);

        app.inspector.diff_height = 10;
        app.inspector.diff_total_rows = 100;
        app.inspector.diff_scroll = 0;
        assert!(app.handle_action(
            Action::ZoomAt {
                col: (diff_rect.x + 2) as u16,
                row: (diff_rect.y + 2) as u16,
                factor: 0.8,
            },
            viewport
        ));
        assert_eq!(app.inspector.diff_scroll, 3);
        assert_eq!(app.camera_zoom(), before_zoom);

        app.inspector.commit_scroll = 0;
        let inner = inspector::inner_rect(commit_rect);
        let lines = inspector::build_commit_lines(&app.state, inner.w);
        let file_line = lines
            .iter()
            .position(|line| line.hit == Hit::File(1))
            .unwrap() as i32;
        let row = inner.y + file_line;
        assert!(app.click_inspector(commit_rect, diff_rect, inner.x + 1, row));
        assert_eq!(app.state.selected_file_path(), Some(b"b.txt".as_slice()));
    }

    #[test]
    fn git_text_is_sanitized_before_drawing() {
        let (state, _m, _p) = synthetic_state("subject \u{1b}[31mred\u{1b}[0m\tplain");
        let mut app = App::new_test();
        app.state = state;
        let viewport = viewport_80x24();
        assert!(press(&mut app, viewport, KeyCode::Enter));
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 80, 24));
        let area = CellRect::from_buffer(&buf);
        app.paint_inspector(&mut buf, area, viewport, ColorDepth::Rgb);
        let text = buffer_text(&buf);
        assert!(!text.contains('\u{1b}'), "{text}");
        assert!(text.contains("red"), "{text}");
        assert!(text.contains("plain"), "{text}");
        assert!(!text.contains("[31m"), "{text}");
    }

    #[test]
    fn clicking_a_commit_opens_the_inspector_even_when_already_selected() {
        let (state, m, _p) = synthetic_state("subject");
        let mut app = App::new_test();
        app.state = state;
        let viewport = viewport_80x24();
        app.prepare_view(viewport);
        let layout = app.layout.clone().expect("layout built from payload");
        let node = layout.node(&m).expect("head node");
        let screen = app.camera.camera.world_to_screen(node.position, viewport);
        let col = ((screen.x - viewport.left()) / CELL_W).floor().max(0.0) as u16;
        let row = ((screen.y - viewport.top()) / CELL_H).floor().max(0.0) as u16;
        assert!(app.handle_action(Action::Click { col, row }, viewport));
        assert!(app.inspector.open);
        assert_eq!(app.inspector.focus, InspectorFocus::Files);
        assert!(press(&mut app, viewport, KeyCode::Esc));
        assert!(!app.inspector.open);
        assert_eq!(app.state.selected_commit_id(), Some(m.as_str()));
        assert!(app.handle_action(Action::Click { col, row }, viewport));
        assert!(app.inspector.open);
    }

    #[test]
    fn clicking_the_minimap_moves_the_camera() {
        let (state, _m, _p) = synthetic_state("subject");
        let mut app = App::new_test();
        app.state = state;
        let viewport = viewport_80x24();
        app.prepare_view(viewport);
        let area = viewport_cells(viewport);
        let hud = hud::layout(area, &app.hud_input());
        let inspector = app.inspector_reserved(area, viewport);
        assert!(app.minimap_rect(area, &hud.reserved, inspector).is_none());

        app.camera.camera.zoom = app.camera.initial_zoom() * 4.0;
        let rect = app
            .minimap_rect(area, &hud.reserved, inspector)
            .expect("minimap visible at 4x zoom");
        let before = app.camera.camera.center;
        assert!(app.handle_action(
            Action::Click {
                col: (rect.x + 2) as u16,
                row: (rect.y + 2) as u16,
            },
            viewport
        ));
        assert_ne!(app.camera.camera.center, before);
        assert!(!app.inspector.open);
    }

    #[test]
    fn inspector_draws_without_panic_at_small_and_tiny_sizes() {
        for (width, height) in [(80u16, 24u16), (20, 5), (1, 1)] {
            let (state, _m, _p) = synthetic_state("subject");
            let mut app = App::new_test();
            app.state = state;
            let viewport = Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(f32::from(width) * CELL_W, f32::from(height) * CELL_H),
            );
            app.inspector.open = true;
            let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
            let area = CellRect::from_buffer(&buf);
            app.paint_inspector(&mut buf, area, viewport, ColorDepth::Rgb);
        }
    }

    fn state_with_diff_error() -> HistoryState {
        let (mut state, _m, _p) = synthetic_state("subject");
        let req = state.request_selected_file_diff();
        assert!(req.is_none(), "no file selected yet");
        assert!(state.select_file(b"a.txt"));
        let req = state.request_selected_file_diff().unwrap();
        apply(
            &mut state,
            req,
            LoadOutcome::FileDiff(Err(albero_core::history::state::LoadFailure {
                kind: albero_core::history::state::ErrorKind::Failed,
                message: "diff failed".to_owned(),
            })),
        );
        assert!(state.diff_error().is_some());
        state
    }

    #[test]
    fn diff_error_retry_is_reachable_from_keyboard_and_mouse() {
        let viewport = viewport_80x24();

        let mut app = App::new_test();
        app.state = state_with_diff_error();
        assert!(press(&mut app, viewport, KeyCode::Enter));
        draw_inspector(&mut app, viewport);
        assert!(press(&mut app, viewport, KeyCode::Tab));
        assert_eq!(app.inspector.focus, InspectorFocus::Diff);
        assert!(press(&mut app, viewport, KeyCode::Char('r')));
        assert!(app.state.diff_error().is_none());

        let mut app = App::new_test();
        app.state = state_with_diff_error();
        assert!(press(&mut app, viewport, KeyCode::Enter));
        let (commit_rect, diff_rect) = app.inspector_rects(viewport).unwrap();
        let inner = inspector::inner_rect(diff_rect);
        assert!(app.click_inspector(commit_rect, diff_rect, inner.x, inner.y));
        assert!(app.state.diff_error().is_none());
    }
}
