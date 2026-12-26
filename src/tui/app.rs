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
use super::hud::HudInput;
use super::input::{Action, Direction};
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
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let generation = self.state.generation();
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
                        self.camera
                            .apply_screenshot_zoom(target, Some(factor), false)
                    }
                    Some(Zoom::Max) => self.camera.apply_screenshot_zoom(target, None, true),
                    None => self.camera.apply_screenshot_zoom(target, Some(1.0), false),
                }
            }
        }
        self.view_generation = Some(generation);
    }

    pub(crate) fn paint_tree(
        &mut self,
        buf: &mut Buffer,
        viewport: Rect,
        depth: ColorDepth,
        reserved: &[CellRect],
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
            reserved,
        };
        tree::paint(buf, &mut self.grid, &mut self.subjects, &ctx, depth);
    }

    pub(crate) fn handle_action(&mut self, action: Action, viewport: Rect) -> bool {
        match action {
            Action::Quit | Action::Inspector | Action::FocusPanel => false,
            Action::Pan(direction) => {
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
                let anchor = Pos2::new(
                    viewport.left() + (f32::from(col) + 0.5) * CELL_W,
                    viewport.top() + (f32::from(row) + 0.5) * CELL_H,
                );
                self.zoom_at(anchor, viewport, factor)
            }
            Action::ResetView => {
                if self.state.error().is_some() {
                    if let Some(request) = self.state.retry() {
                        self.loader.submit(request);
                        return true;
                    }
                    return false;
                }
                let before = self.camera.camera;
                self.camera.reset_to_initial(viewport);
                self.camera.camera != before
            }
            Action::NextCommit => self.step_selection(1),
            Action::PrevCommit => self.step_selection(-1),
            Action::Deselect => {
                if self.state.clear_selection() {
                    true
                } else if self.state.notice().is_some() {
                    self.state.dismiss_notice();
                    true
                } else {
                    false
                }
            }
            Action::ToggleTreeOnly => {
                self.tree_only = !self.tree_only;
                true
            }
            Action::Click { col, row } => self.click_at(viewport, col, row),
        }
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
        }
        changed
    }

    fn click_at(&mut self, viewport: Rect, col: u16, row: u16) -> bool {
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
                if self.state.selected_commit_id() == Some(id.as_str()) {
                    false
                } else {
                    self.state.select_commit(&id)
                }
            }
            None => self.state.clear_selection(),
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
        }
    }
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
