// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::git::{CommitChanges, FileDiff, GitError, Repository};
use crate::history::state::{
    ErrorKind, HistoryPayload, LoadFailure, LoadOutcome, RepositoryInfo, WorkerRequest,
    WorkerRequestKind, WorkerResponse,
};
use crate::tree_layout::TreeLayout;

type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct HistoryLoader {
    shared: Option<Arc<SharedState>>,
    worker: Option<JoinHandle<()>>,
    response_sender: Sender<WorkerResponse>,
    wake: Wake,
    spawn_error: Option<String>,
}

impl HistoryLoader {
    pub fn new(
        response_sender: Sender<WorkerResponse>,
        wake: impl Fn() + Send + Sync + 'static,
        shape_seed: u64,
    ) -> Self {
        let shared = Arc::new(SharedState::default());
        let worker_shared = Arc::clone(&shared);
        let worker_sender = response_sender.clone();
        let wake: Wake = Arc::new(wake);
        let worker_wake = Arc::clone(&wake);
        match std::thread::Builder::new()
            .name("albero-history-loader".to_owned())
            .spawn(move || worker_loop(worker_shared, worker_sender, worker_wake, shape_seed))
        {
            Ok(worker) => Self {
                shared: Some(shared),
                worker: Some(worker),
                response_sender,
                wake,
                spawn_error: None,
            },
            Err(err) => Self {
                shared: None,
                worker: None,
                response_sender,
                wake,
                spawn_error: Some(format!("could not start history loader: {err}")),
            },
        }
    }

    pub fn submit(&self, request: WorkerRequest) {
        if let Some(shared) = &self.shared {
            shared.submit_request(request);
            return;
        }

        let failure = LoadFailure {
            kind: ErrorKind::Failed,
            message: self
                .spawn_error
                .clone()
                .unwrap_or_else(|| "history loader is unavailable".to_owned()),
        };
        let outcome = match &request.kind {
            WorkerRequestKind::First { .. } => LoadOutcome::First(Err(failure)),
            WorkerRequestKind::CommitDetails { .. } => LoadOutcome::CommitDetails(Err(failure)),
            WorkerRequestKind::CommitChanges { .. } => LoadOutcome::CommitChanges(Err(failure)),
            WorkerRequestKind::FileDiff { .. } => LoadOutcome::FileDiff(Err(failure)),
        };
        let _ = self.response_sender.send(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome,
        });
        (self.wake)();
    }
}

impl Drop for HistoryLoader {
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            let pending = shared
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            shared.shutdown.store(true, Ordering::Release);
            if let Some(cancel) = shared
                .lifecycle_cancel
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_ref()
            {
                cancel.store(true, Ordering::Release);
            }
            shared.ready.notify_all();
            drop(pending);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Clone, Copy)]
enum RequestCategory {
    Lifecycle,
    CommitDetails,
    CommitChanges,
    FileDiff,
}

fn category_for(kind: &WorkerRequestKind) -> RequestCategory {
    match kind {
        WorkerRequestKind::First { .. } => RequestCategory::Lifecycle,
        WorkerRequestKind::CommitDetails { .. } => RequestCategory::CommitDetails,
        WorkerRequestKind::CommitChanges { .. } => RequestCategory::CommitChanges,
        WorkerRequestKind::FileDiff { .. } => RequestCategory::FileDiff,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum FairCursor {
    #[default]
    CommitDetails,
    CommitChanges,
    FileDiff,
}

impl FairCursor {
    fn next(self) -> Self {
        match self {
            Self::CommitDetails => Self::CommitChanges,
            Self::CommitChanges => Self::FileDiff,
            Self::FileDiff => Self::CommitDetails,
        }
    }
}

#[derive(Default)]
struct PendingRequests {
    lifecycle: Option<WorkerRequest>,
    details: Option<WorkerRequest>,
    commit_changes: Option<WorkerRequest>,
    file_diff: Option<WorkerRequest>,
}

impl PendingRequests {
    fn take_next(&mut self, fair: &mut FairCursor) -> Option<WorkerRequest> {
        if let Some(request) = self.lifecycle.take() {
            return Some(request);
        }
        let mut category = *fair;
        for _ in 0..3 {
            let request = match category {
                FairCursor::CommitDetails => self.details.take(),
                FairCursor::CommitChanges => self.commit_changes.take(),
                FairCursor::FileDiff => self.file_diff.take(),
            };
            if request.is_some() {
                *fair = category.next();
                return request;
            }
            category = category.next();
        }
        None
    }
}

#[derive(Default)]
struct SharedState {
    pending: Mutex<PendingRequests>,
    ready: Condvar,
    shutdown: AtomicBool,
    lifecycle_cancel: Mutex<Option<Arc<AtomicBool>>>,
    current_generation: AtomicU64,
    latest_lifecycle_id: AtomicU64,
    latest_details_id: AtomicU64,
    latest_changes_id: AtomicU64,
    latest_diff_id: AtomicU64,
}

impl SharedState {
    fn submit_request(&self, request: WorkerRequest) {
        let mut pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if !matches!(request.kind, WorkerRequestKind::First { .. })
            && request.generation != self.current_generation.load(Ordering::Acquire)
        {
            return;
        }

        match &request.kind {
            WorkerRequestKind::First { .. } => {
                if let Some(old) = self
                    .lifecycle_cancel
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take()
                {
                    old.store(true, Ordering::Release);
                }
                let cancel = Arc::new(AtomicBool::new(false));
                *self
                    .lifecycle_cancel
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(cancel);
                self.current_generation
                    .store(request.generation, Ordering::Release);
                self.latest_lifecycle_id
                    .store(request.request_id, Ordering::Release);
                self.latest_details_id.store(0, Ordering::Release);
                self.latest_changes_id.store(0, Ordering::Release);
                self.latest_diff_id.store(0, Ordering::Release);
                pending.details = None;
                pending.commit_changes = None;
                pending.file_diff = None;
                pending.lifecycle = Some(request);
            }
            WorkerRequestKind::CommitDetails { .. } => {
                self.latest_details_id
                    .store(request.request_id, Ordering::Release);
                pending.details = Some(request);
            }
            WorkerRequestKind::CommitChanges { .. } => {
                self.latest_changes_id
                    .store(request.request_id, Ordering::Release);
                self.latest_diff_id.store(0, Ordering::Release);
                pending.file_diff = None;
                pending.commit_changes = Some(request);
            }
            WorkerRequestKind::FileDiff { .. } => {
                self.latest_diff_id
                    .store(request.request_id, Ordering::Release);
                pending.file_diff = Some(request);
            }
        }
        drop(pending);
        self.ready.notify_one();
    }

    fn is_current(&self, generation: u64, request_id: u64, category: RequestCategory) -> bool {
        if self.current_generation.load(Ordering::Acquire) != generation {
            return false;
        }
        let latest = match category {
            RequestCategory::Lifecycle => &self.latest_lifecycle_id,
            RequestCategory::CommitDetails => &self.latest_details_id,
            RequestCategory::CommitChanges => &self.latest_changes_id,
            RequestCategory::FileDiff => &self.latest_diff_id,
        };
        latest.load(Ordering::Acquire) == request_id
    }

    fn lifecycle_cancel(&self) -> Arc<AtomicBool> {
        self.lifecycle_cancel
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)))
    }
}

fn worker_loop(
    shared: Arc<SharedState>,
    sender: Sender<WorkerResponse>,
    wake: Wake,
    shape_seed: u64,
) {
    let mut fair_cursor = FairCursor::default();
    loop {
        let request = {
            let mut pending = shared
                .pending
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            loop {
                if shared.shutdown.load(Ordering::Acquire) {
                    break None;
                }
                if let Some(request) = pending.take_next(&mut fair_cursor) {
                    break Some(request);
                }
                pending = shared
                    .ready
                    .wait(pending)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        let Some(request) = request else {
            break;
        };
        if shared.shutdown.load(Ordering::Acquire) {
            break;
        }
        if let Some(response) = execute(request, &shared, &sender, &wake, shape_seed) {
            if shared.shutdown.load(Ordering::Acquire) {
                break;
            }
            let _ = sender.send(response);
            wake();
        }
    }
}

enum StepError {
    Canceled,
    Failed(LoadFailure),
}

fn execute(
    request: WorkerRequest,
    shared: &SharedState,
    sender: &Sender<WorkerResponse>,
    wake: &Wake,
    shape_seed: u64,
) -> Option<WorkerResponse> {
    let generation = request.generation;
    let request_id = request.request_id;
    let category = category_for(&request.kind);
    if !shared.is_current(generation, request_id, category) {
        return None;
    }

    let outcome = match request.kind {
        WorkerRequestKind::First { path } => {
            match load_first_history(
                &path, shared, generation, request_id, category, sender, wake, shape_seed,
            ) {
                Ok(payload) => LoadOutcome::First(Ok(payload)),
                Err(StepError::Failed(failure)) => LoadOutcome::First(Err(failure)),
                Err(StepError::Canceled) => return None,
            }
        }
        WorkerRequestKind::CommitDetails { path, commit_id } => {
            match load_commit_details(&path, &commit_id, shared, generation, request_id, category) {
                Ok(commit) => LoadOutcome::CommitDetails(Ok(commit)),
                Err(StepError::Failed(failure)) => LoadOutcome::CommitDetails(Err(failure)),
                Err(StepError::Canceled) => return None,
            }
        }
        WorkerRequestKind::CommitChanges {
            path,
            commit_id,
            parent_index,
        } => match load_commit_changes(
            &path,
            &commit_id,
            parent_index,
            shared,
            generation,
            request_id,
            category,
        ) {
            Ok(changes) => LoadOutcome::CommitChanges(Ok(changes)),
            Err(StepError::Failed(failure)) => LoadOutcome::CommitChanges(Err(failure)),
            Err(StepError::Canceled) => return None,
        },
        WorkerRequestKind::FileDiff {
            path,
            commit_id,
            parent_index,
            file_path,
        } => match load_file_diff(
            &path,
            &commit_id,
            parent_index,
            &file_path,
            shared,
            generation,
            request_id,
            category,
        ) {
            Ok(diff) => LoadOutcome::FileDiff(Ok(diff)),
            Err(StepError::Failed(failure)) => LoadOutcome::FileDiff(Err(failure)),
            Err(StepError::Canceled) => return None,
        },
    };

    if !shared.is_current(generation, request_id, category) {
        return None;
    }
    Some(WorkerResponse {
        generation,
        request_id,
        outcome,
    })
}

#[allow(clippy::too_many_arguments)]
fn load_first_history(
    path: &str,
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
    sender: &Sender<WorkerResponse>,
    wake: &Wake,
    shape_seed: u64,
) -> Result<HistoryPayload, StepError> {
    ensure_current(shared, generation, request_id, category)?;
    let repository = Repository::open(path).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let overview = repository.overview().map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let repository_info = RepositoryInfo {
        input_path: path.to_owned(),
        worktree: overview.worktree,
        git_dir: overview.git_dir,
        is_bare: overview.is_bare,
        head: overview.head,
        branches: overview.branches,
        tags: overview.tags,
    };
    let cancel = shared.lifecycle_cancel();
    let mut last_progress: Option<Instant> = None;
    let history = repository
        .walk_all_with_updates(
            &cancel,
            &mut |_| {},
            Some(&mut |partial| {
                let should_send = match last_progress {
                    None => true,
                    Some(at) => at.elapsed() >= Duration::from_millis(250),
                };
                if !should_send || !shared.is_current(generation, request_id, category) {
                    return;
                }
                last_progress = Some(Instant::now());
                let layout =
                    TreeLayout::build_from_repository(&repository_info, partial, shape_seed);
                let _ = sender.send(WorkerResponse {
                    generation,
                    request_id,
                    outcome: LoadOutcome::Progress(HistoryPayload {
                        repository: repository_info.clone(),
                        history: partial.clone(),
                        layout: Some(layout),
                    }),
                });
                wake();
            }),
        )
        .map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let layout = TreeLayout::build_from_repository(&repository_info, &history, shape_seed);
    Ok(HistoryPayload {
        repository: repository_info,
        history,
        layout: Some(layout),
    })
}

fn load_commit_details(
    path: &str,
    commit_id: &str,
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
) -> Result<crate::git::Commit, StepError> {
    ensure_current(shared, generation, request_id, category)?;
    let repository = Repository::open(path).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let commit = repository.commit_details(commit_id).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    Ok(commit)
}

fn load_commit_changes(
    path: &str,
    commit_id: &str,
    parent_index: Option<usize>,
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
) -> Result<CommitChanges, StepError> {
    ensure_current(shared, generation, request_id, category)?;
    let repository = Repository::open(path).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let changes = repository
        .commit_changes(commit_id, parent_index)
        .map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    Ok(changes)
}

#[allow(clippy::too_many_arguments)]
fn load_file_diff(
    path: &str,
    commit_id: &str,
    parent_index: Option<usize>,
    file_path: &[u8],
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
) -> Result<FileDiff, StepError> {
    ensure_current(shared, generation, request_id, category)?;
    let repository = Repository::open(path).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let cancel = || !shared.is_current(generation, request_id, category);
    let diff = match repository.file_diff_cancellable(commit_id, parent_index, file_path, &cancel) {
        Ok(diff) => diff,
        Err(GitError::Canceled) => return Err(StepError::Canceled),
        Err(err) => return Err(git_step(err)),
    };
    ensure_current(shared, generation, request_id, category)?;
    Ok(diff)
}

fn ensure_current(
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
) -> Result<(), StepError> {
    if shared.is_current(generation, request_id, category) {
        Ok(())
    } else {
        Err(StepError::Canceled)
    }
}

fn git_step(err: GitError) -> StepError {
    StepError::Failed(failure_from_git(err))
}

fn failure_from_git(err: GitError) -> LoadFailure {
    let kind = match &err {
        GitError::PathNotFound(_) | GitError::NotARepository(_) => ErrorKind::NotARepository,
        GitError::UnsupportedObjectFormat(_)
        | GitError::InvalidArgument(_)
        | GitError::Canceled
        | GitError::Read { .. } => ErrorKind::Failed,
    };
    LoadFailure {
        kind,
        message: err.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use gix::bstr::BStr;
    use gix::refs::FullName;
    use gix::refs::transaction::{PreviousValue, RefEdit};

    use super::*;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("albero-loader-{label}-{}-{id}", std::process::id()));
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

    fn init_repo(path: &Path, count: usize) -> String {
        let repo = gix::init(path).unwrap();
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let mut parent = None;
        let mut last = None;
        for index in 0..count {
            let time = format!("{} +0000", 1000 + index);
            let signature = gix::actor::SignatureRef {
                name: BStr::new("Author"),
                email: BStr::new("author@example.com"),
                time: &time,
            };
            let parents: Vec<_> = parent.into_iter().collect();
            let commit = repo
                .new_commit_as(
                    signature,
                    signature,
                    format!("commit {index}"),
                    repo.empty_tree().id,
                    parents,
                )
                .unwrap();
            parent = Some(commit.id);
            last = Some(commit.id);
        }
        let last = last.unwrap();
        let full: FullName = "refs/heads/main".try_into().unwrap();
        let edit = RefEdit::update(full, last, PreviousValue::Any, "");
        let time = "0 +0000";
        let committer = gix::actor::SignatureRef {
            name: BStr::new("Author"),
            email: BStr::new("author@example.com"),
            time,
        };
        repo.edit_references_as(Some(edit), Some(committer))
            .unwrap();
        last.to_string()
    }

    fn request(kind: WorkerRequestKind) -> WorkerRequest {
        WorkerRequest {
            generation: 1,
            request_id: 1,
            kind,
        }
    }

    #[test]
    fn worker_loads_full_history_with_progress_and_lazy_details() {
        let dir = TempDir::new("full");
        let head = init_repo(&dir.path, 300);
        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, || {}, 0);
        loader.submit(request(WorkerRequestKind::First {
            path: dir.path.to_string_lossy().into_owned(),
        }));
        let mut progress_counts = Vec::new();
        let history = loop {
            let response = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
            match response.outcome {
                LoadOutcome::Progress(payload) => {
                    assert!(payload.layout.is_some());
                    progress_counts.push(payload.history.commits.len())
                }
                LoadOutcome::First(Ok(payload)) => {
                    assert!(payload.layout.is_some());
                    break payload.history;
                }
                other => panic!("unexpected outcome: {other:?}"),
            }
        };
        assert!(!progress_counts.is_empty());
        assert!(progress_counts.iter().all(|&count| count < 300));
        assert_eq!(history.commits.len(), 300);
        assert!(history.refs.iter().any(|(name, _)| name == "main"));

        let details_request = WorkerRequest {
            generation: 1,
            request_id: 2,
            kind: WorkerRequestKind::CommitDetails {
                path: dir.path.to_string_lossy().into_owned(),
                commit_id: head,
            },
        };
        loader.submit(details_request);
        let response = receiver.recv_timeout(Duration::from_secs(10)).unwrap();
        match response.outcome {
            LoadOutcome::CommitDetails(Ok(commit)) => {
                assert_eq!(commit.message, "commit 299");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    #[test]
    fn worker_payloads_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<WorkerRequest>();
        assert_send::<WorkerResponse>();
        assert_send::<HistoryPayload>();
    }

    fn missing_path(id: u64) -> String {
        std::env::temp_dir()
            .join(format!("albero-missing-{}-{id}", std::process::id()))
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn background_worker_returns_missing_path_error() {
        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, || {}, 0);
        loader.submit(WorkerRequest {
            generation: 3,
            request_id: 9,
            kind: WorkerRequestKind::First {
                path: missing_path(1),
            },
        });
        let response = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(response.generation, 3);
        assert_eq!(response.request_id, 9);
        match response.outcome {
            LoadOutcome::First(Err(failure)) => {
                assert_eq!(failure.kind, ErrorKind::NotARepository);
                assert!(failure.message.contains("does not exist"));
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    #[test]
    fn rapid_submissions_complete_the_latest_request() {
        let (sender, receiver) = mpsc::channel();
        let loader = HistoryLoader::new(sender, || {}, 0);
        for id in 1..=64u64 {
            loader.submit(WorkerRequest {
                generation: id,
                request_id: id,
                kind: WorkerRequestKind::First {
                    path: missing_path(id),
                },
            });
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut saw_latest = false;
        while Instant::now() < deadline {
            match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(response) => {
                    if response.request_id == 64 {
                        assert_eq!(response.generation, 64);
                        saw_latest = true;
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(saw_latest, "latest request did not complete");
    }

    #[test]
    fn obsolete_expensive_diff_cancels_and_newer_file_request_is_ready() {
        use std::cell::Cell;

        let shared = SharedState::default();
        shared.submit_request(WorkerRequest {
            generation: 1,
            request_id: 1,
            kind: WorkerRequestKind::First {
                path: "repo".to_owned(),
            },
        });
        let mut fair = FairCursor::default();
        {
            let mut pending = shared.pending.lock().unwrap();
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 1);
        }
        shared.submit_request(WorkerRequest {
            generation: 1,
            request_id: 2,
            kind: WorkerRequestKind::FileDiff {
                path: "repo".to_owned(),
                commit_id: "commit".to_owned(),
                parent_index: None,
                file_path: b"expensive.txt".to_vec(),
            },
        });
        {
            let mut pending = shared.pending.lock().unwrap();
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 2);
        }

        let old: String = (0..1500).map(|index| format!("old-{index}\n")).collect();
        let new: String = (0..1500).map(|index| format!("new-{index}\n")).collect();
        let checks = Cell::new(0usize);
        let cancel = || {
            let next = checks.get() + 1;
            checks.set(next);
            if next == 12 {
                shared.submit_request(WorkerRequest {
                    generation: 1,
                    request_id: 3,
                    kind: WorkerRequestKind::FileDiff {
                        path: "repo".to_owned(),
                        commit_id: "commit".to_owned(),
                        parent_index: None,
                        file_path: b"newer.txt".to_vec(),
                    },
                });
            }
            !shared.is_current(1, 2, RequestCategory::FileDiff)
        };
        let result =
            crate::git::build_text_diff_cancellable(old.as_bytes(), new.as_bytes(), &cancel);
        assert!(
            result.is_err(),
            "canceled diff must not return a complete result"
        );
        assert_eq!(checks.get(), 12);
        assert!(!shared.is_current(1, 2, RequestCategory::FileDiff));
        assert!(shared.is_current(1, 3, RequestCategory::FileDiff));
        let mut pending = shared.pending.lock().unwrap();
        let next = pending.take_next(&mut fair).unwrap();
        assert_eq!(next.request_id, 3);
        assert!(matches!(next.kind, WorkerRequestKind::FileDiff { .. }));
    }

    #[test]
    fn selection_changes_supersede_older_changes_and_diff_work() {
        let shared = SharedState::default();
        shared.submit_request(WorkerRequest {
            generation: 1,
            request_id: 1,
            kind: WorkerRequestKind::First {
                path: "repo".to_owned(),
            },
        });
        {
            let mut pending = shared.pending.lock().unwrap();
            let mut fair = FairCursor::default();
            pending.take_next(&mut fair).unwrap();
        }
        shared.submit_request(WorkerRequest {
            generation: 1,
            request_id: 2,
            kind: WorkerRequestKind::CommitChanges {
                path: "repo".to_owned(),
                commit_id: "first".to_owned(),
                parent_index: None,
            },
        });
        assert!(shared.is_current(1, 2, RequestCategory::CommitChanges));
        shared.submit_request(WorkerRequest {
            generation: 1,
            request_id: 3,
            kind: WorkerRequestKind::FileDiff {
                path: "repo".to_owned(),
                commit_id: "first".to_owned(),
                parent_index: None,
                file_path: b"a.txt".to_vec(),
            },
        });
        assert!(shared.is_current(1, 3, RequestCategory::FileDiff));
        shared.submit_request(WorkerRequest {
            generation: 1,
            request_id: 4,
            kind: WorkerRequestKind::CommitChanges {
                path: "repo".to_owned(),
                commit_id: "second".to_owned(),
                parent_index: None,
            },
        });
        assert!(!shared.is_current(1, 2, RequestCategory::CommitChanges));
        assert!(!shared.is_current(1, 3, RequestCategory::FileDiff));
        assert!(shared.is_current(1, 4, RequestCategory::CommitChanges));
        let pending = shared.pending.lock().unwrap();
        assert!(pending.file_diff.is_none());
        assert_eq!(pending.commit_changes.as_ref().unwrap().request_id, 4);
    }
}
