use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::history_state::{HistoryState, WorkerRequest, WorkerResponse};
use crate::loader::HistoryLoader;
use crate::ui::{self, UiAction};

pub struct AlberoApp {
    state: HistoryState,
    cache: ui::HistoryCache,
    loader: HistoryLoader,
    receiver: Receiver<WorkerResponse>,
    ctx: egui::Context,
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
        ui::apply_theme(&cc.egui_ctx);
        let (sender, receiver) = mpsc::channel();
        let mut state = HistoryState::new();
        let initial_request = start_session(&mut state, std::env::current_dir());
        let loader = HistoryLoader::new(sender, cc.egui_ctx.clone());
        if let Some(request) = initial_request {
            loader.submit(request);
        }
        Self {
            state,
            cache: ui::HistoryCache::default(),
            loader,
            receiver,
            ctx: cc.egui_ctx.clone(),
        }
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
                UiAction::Refresh => self.state.refresh(),
                UiAction::Retry => self.state.retry(),
                UiAction::RestartHistory => self.state.restart_history(),
                UiAction::LoadMore => self.state.request_next_page(),
                UiAction::RetryChanges => self.state.retry_changes(),
                UiAction::RetryDiff => self.state.retry_diff(),
            };
            self.spawn(request);
        }
        self.ctx.request_repaint();
    }

    fn sync_inspector_requests(&mut self) -> bool {
        let mut submitted = false;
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
}

impl eframe::App for AlberoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_responses();
        self.sync_inspector_requests();
        let mut actions = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(ui::BACKGROUND))
            .show(ui, |ui| {
                actions = ui::render(ui, &mut self.state, &mut self.cache);
            });
        let had_actions = !actions.is_empty();
        self.apply_actions(actions);
        let submitted_inspector = self.sync_inspector_requests();
        if had_actions || submitted_inspector {
            self.ctx.request_repaint();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::BACKGROUND.to_normalized_gamma_f32()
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
            time: &time,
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
        repo.edit_reference(edit).unwrap();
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
        let loader = HistoryLoader::new(sender, egui::Context::default());
        loader.submit(request);
        let response = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("startup response");
        assert!(state.apply_response(response).is_none());

        assert_eq!(state.loading(), LoadingState::Idle);
        assert_eq!(state.commit_count(), 1);
        assert_eq!(state.selected_commit_id(), Some(commit_id.as_str()));
        assert_eq!(state.selected_commit().unwrap().message, "root commit");
        assert!(state.end_of_history());
        let repository = state.repository().unwrap();
        assert_eq!(repository.input_path, expected_path);
        assert_eq!(repository.worktree.as_deref(), Some(dir.path.as_path()));

        let refresh = state.refresh().expect("refresh request");
        match &refresh.kind {
            WorkerRequestKind::First { path } => assert_eq!(path, &expected_path),
            other => panic!("unexpected refresh request: {other:?}"),
        }
        assert_eq!(state.repository().unwrap().input_path, expected_path);
    }

    #[test]
    fn startup_outside_repository_shows_welcome_without_error() {
        let dir = TempDir::new("app-startup-outside");
        let mut state = HistoryState::new();
        let request = start_session(&mut state, Ok(dir.path.clone())).expect("startup request");

        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, egui::Context::default());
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
        assert!(state.refresh().is_none());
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
}
