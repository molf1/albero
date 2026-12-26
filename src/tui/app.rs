// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use albero_core::git::{Branch, Head};
use albero_core::history::loader::HistoryLoader;
use albero_core::history::state::{HistoryState, LoadingState, WorkerResponse};
use albero_core::scale::tree_maturity;

use super::camera::{self, CanvasState};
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
    zoom: Option<Zoom>,
    focus: Option<String>,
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
            zoom,
            focus,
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
        match self.status() {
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

    pub(crate) fn prepare_view(&mut self, viewport: Rect) {
        self.poll();
        let Some(layout) = self.state.layout_shared().cloned() else {
            return;
        };
        let generation = self.state.generation();
        let commits = self.state.commit_count();
        let points: Vec<_> = layout.nodes.iter().map(|node| node.position).collect();
        let min_neighbor = camera::min_neighbor_distance(&points);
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
            min_neighbor,
        );
        if self.state.loading() != LoadingState::Idle || self.view_generation == Some(generation) {
            return;
        }
        if self.zoom.is_some() || self.focus.is_some() {
            let focus_id = self.focus.as_deref().and_then(|name| {
                let found = self
                    .state
                    .repository()
                    .and_then(|repo| focus_commit_id(&repo.branches, name));
                if found.is_none() {
                    eprintln!("albero: focus branch '{name}' not found; using HEAD");
                }
                found
            });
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
