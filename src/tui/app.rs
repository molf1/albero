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

use super::camera::{self, CanvasState};
use super::color_depth::ColorDepth;
use super::tree::{self, GlyphGrid, SubjectStore};
use crate::Zoom;
use crate::config;
use crate::geom2d::Rect;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppStatus {
    Loading,
    Empty {
        name: String,
        commits: usize,
    },
    Error {
        name: Option<String>,
        commits: usize,
        message: String,
    },
    Ready {
        name: String,
        commits: usize,
    },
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
        }
    }

    pub(crate) fn poll(&mut self) {
        while let Ok(response) = self.receiver.try_recv() {
            if let Some(request) = self.state.apply_response(response) {
                self.loader.submit(request);
            }
        }
    }

    pub(crate) fn status(&self) -> AppStatus {
        let name = self.state.repository().map(|repo| repo.display_name());
        let commits = self.state.commit_count();
        if self.state.loading() == LoadingState::Initial {
            return AppStatus::Loading;
        }
        if let Some(error) = self.state.error() {
            return AppStatus::Error {
                name,
                commits,
                message: error.message.clone(),
            };
        }
        if let Some(error) = &self.startup_error {
            return AppStatus::Error {
                name,
                commits,
                message: error.clone(),
            };
        }
        let Some(name) = name else {
            return AppStatus::Error {
                name: None,
                commits,
                message: "not a git repository".to_owned(),
            };
        };
        if commits == 0 {
            AppStatus::Empty { name, commits }
        } else {
            AppStatus::Ready { name, commits }
        }
    }

    pub(crate) fn is_loading(&self) -> bool {
        matches!(self.status(), AppStatus::Loading)
    }

    pub(crate) fn title(&self) -> String {
        let title = match self.status() {
            AppStatus::Loading => {
                let name = self
                    .state
                    .repository()
                    .map(|repo| repo.display_name())
                    .unwrap_or_else(|| "albero".to_owned());
                format!("{name}  {} commits  loading", self.state.commit_count())
            }
            AppStatus::Empty { name, commits } => format!("{name}  {commits} commits  empty"),
            AppStatus::Error {
                name,
                commits,
                message,
            } => {
                let name = name.unwrap_or_else(|| "albero".to_owned());
                format!("{name}  {commits} commits  error: {message}")
            }
            AppStatus::Ready { name, commits } => format!("{name}  {commits} commits  ready"),
        };
        match &self.focus_warning {
            Some(warning) => format!("{title}  warning: {warning}"),
            None => title,
        }
    }

    pub(crate) fn wait_settled(&mut self, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        loop {
            self.poll();
            match self.status() {
                AppStatus::Loading => {}
                AppStatus::Ready { .. } | AppStatus::Empty { .. } => return Ok(()),
                AppStatus::Error { message, .. } => return Err(message),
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

    pub(crate) fn paint_tree(&mut self, buf: &mut Buffer, viewport: Rect, depth: ColorDepth) {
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
        };
        tree::paint(buf, &mut self.grid, &mut self.subjects, &ctx, depth);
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
