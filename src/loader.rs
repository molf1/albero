use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use eframe::egui;

use crate::git::{
    CommitChanges, CommitPage, FileDiff, GitError, GraphState, HistoryCursor, Repository,
};
use crate::history_state::{
    ErrorKind, FirstPagePayload, INITIAL_PAGE_SIZE, LoadFailure, LoadOutcome, NEXT_PAGE_SIZE,
    PagePayload, RepositoryInfo, WorkerRequest, WorkerRequestKind, WorkerResponse,
};

pub struct HistoryLoader {
    shared: Option<Arc<SharedState>>,
    worker: Option<JoinHandle<()>>,
    response_sender: Sender<WorkerResponse>,
    ctx: egui::Context,
    spawn_error: Option<String>,
}

impl HistoryLoader {
    pub fn new(response_sender: Sender<WorkerResponse>, ctx: egui::Context) -> Self {
        let shared = Arc::new(SharedState::default());
        let worker_shared = Arc::clone(&shared);
        let worker_sender = response_sender.clone();
        let worker_ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("albero-history-loader".to_owned())
            .spawn(move || worker_loop(worker_shared, worker_sender, worker_ctx))
        {
            Ok(worker) => Self {
                shared: Some(shared),
                worker: Some(worker),
                response_sender,
                ctx,
                spawn_error: None,
            },
            Err(err) => Self {
                shared: None,
                worker: None,
                response_sender,
                ctx,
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
            WorkerRequestKind::More { .. } => LoadOutcome::More(Err(failure)),
            WorkerRequestKind::CommitChanges { .. } => LoadOutcome::CommitChanges(Err(failure)),
            WorkerRequestKind::FileDiff { .. } => LoadOutcome::FileDiff(Err(failure)),
        };
        let _ = self.response_sender.send(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome,
        });
        self.ctx.request_repaint();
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
    Pagination,
    CommitChanges,
    FileDiff,
}

fn category_for(kind: &WorkerRequestKind) -> RequestCategory {
    match kind {
        WorkerRequestKind::First { .. } => RequestCategory::Lifecycle,
        WorkerRequestKind::More { .. } => RequestCategory::Pagination,
        WorkerRequestKind::CommitChanges { .. } => RequestCategory::CommitChanges,
        WorkerRequestKind::FileDiff { .. } => RequestCategory::FileDiff,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FairCursor {
    Pagination,
    CommitChanges,
    FileDiff,
}

impl Default for FairCursor {
    fn default() -> Self {
        Self::Pagination
    }
}

impl FairCursor {
    fn next(self) -> Self {
        match self {
            Self::Pagination => Self::CommitChanges,
            Self::CommitChanges => Self::FileDiff,
            Self::FileDiff => Self::Pagination,
        }
    }
}

#[derive(Default)]
struct PendingRequests {
    lifecycle: Option<WorkerRequest>,
    pagination: Option<WorkerRequest>,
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
                FairCursor::Pagination => self.pagination.take(),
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
    current_generation: AtomicU64,
    latest_lifecycle_id: AtomicU64,
    latest_pagination_id: AtomicU64,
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
                self.current_generation
                    .store(request.generation, Ordering::Release);
                self.latest_lifecycle_id
                    .store(request.request_id, Ordering::Release);
                self.latest_pagination_id.store(0, Ordering::Release);
                self.latest_changes_id.store(0, Ordering::Release);
                self.latest_diff_id.store(0, Ordering::Release);
                pending.pagination = None;
                pending.commit_changes = None;
                pending.file_diff = None;
                pending.lifecycle = Some(request);
            }
            WorkerRequestKind::More { .. } => {
                self.latest_pagination_id
                    .store(request.request_id, Ordering::Release);
                pending.pagination = Some(request);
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
            RequestCategory::Pagination => &self.latest_pagination_id,
            RequestCategory::CommitChanges => &self.latest_changes_id,
            RequestCategory::FileDiff => &self.latest_diff_id,
        };
        latest.load(Ordering::Acquire) == request_id
    }
}

fn worker_loop(shared: Arc<SharedState>, sender: Sender<WorkerResponse>, ctx: egui::Context) {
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
        if let Some(response) = execute(request, &shared) {
            if shared.shutdown.load(Ordering::Acquire) {
                break;
            }
            let _ = sender.send(response);
            ctx.request_repaint();
        }
    }
}

enum StepError {
    Canceled,
    Failed(LoadFailure),
}

fn execute(request: WorkerRequest, shared: &SharedState) -> Option<WorkerResponse> {
    let generation = request.generation;
    let request_id = request.request_id;
    let category = category_for(&request.kind);
    if !shared.is_current(generation, request_id, category) {
        return None;
    }

    let outcome = match request.kind {
        WorkerRequestKind::First { path } => {
            match load_first_page(&path, shared, generation, request_id, category) {
                Ok(payload) => LoadOutcome::First(Ok(payload)),
                Err(StepError::Failed(failure)) => LoadOutcome::First(Err(failure)),
                Err(StepError::Canceled) => return None,
            }
        }
        WorkerRequestKind::More {
            path,
            cursor,
            graph_state,
        } => match load_next_page(
            &path,
            cursor,
            graph_state,
            shared,
            generation,
            request_id,
            category,
        ) {
            Ok(payload) => LoadOutcome::More(Ok(payload)),
            Err(StepError::Failed(failure)) => LoadOutcome::More(Err(failure)),
            Err(StepError::Canceled) => return None,
        },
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

fn load_first_page(
    path: &str,
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
) -> Result<FirstPagePayload, StepError> {
    ensure_current(shared, generation, request_id, category)?;
    let repository = Repository::open(path).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let overview = repository.overview().map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let history_page = repository
        .history_page(None, INITIAL_PAGE_SIZE)
        .map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let graph_page = layout_page(history_page, GraphState::new());
    ensure_current(shared, generation, request_id, category)?;
    Ok(FirstPagePayload {
        repository: RepositoryInfo {
            input_path: path.to_owned(),
            worktree: overview.worktree,
            git_dir: overview.git_dir,
            is_bare: overview.is_bare,
            head: overview.head,
            branches: overview.branches,
        },
        page: graph_page,
    })
}

fn load_next_page(
    path: &str,
    cursor: HistoryCursor,
    graph_state: GraphState,
    shared: &SharedState,
    generation: u64,
    request_id: u64,
    category: RequestCategory,
) -> Result<PagePayload, StepError> {
    ensure_current(shared, generation, request_id, category)?;
    let repository = Repository::open(path).map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let history_page = repository
        .history_page(Some(cursor), NEXT_PAGE_SIZE)
        .map_err(git_step)?;
    ensure_current(shared, generation, request_id, category)?;
    let page = layout_page(history_page, graph_state);
    ensure_current(shared, generation, request_id, category)?;
    Ok(page)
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

fn layout_page(history_page: CommitPage, mut graph_state: GraphState) -> PagePayload {
    let next_cursor = history_page.next_cursor.clone();
    let has_more = history_page.has_more;
    let graph_page = graph_state.layout_commit_page(history_page);
    PagePayload {
        graph_page,
        next_cursor,
        has_more,
    }
}

fn git_step(err: GitError) -> StepError {
    StepError::Failed(failure_from_git(err))
}

fn failure_from_git(err: GitError) -> LoadFailure {
    let kind = match &err {
        GitError::InvalidCursor(_) => ErrorKind::InvalidCursor,
        GitError::IncompatibleCursor(_) => ErrorKind::IncompatibleCursor,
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
    use super::*;
    use crate::history_state::LoadOutcome;

    #[test]
    fn page_sizes_stay_within_history_batch_cap() {
        const MAX_HISTORY_BATCH: usize = 200;
        assert!(INITIAL_PAGE_SIZE > 0 && INITIAL_PAGE_SIZE <= MAX_HISTORY_BATCH);
        assert!(NEXT_PAGE_SIZE > 0 && NEXT_PAGE_SIZE <= MAX_HISTORY_BATCH);
        assert_eq!(INITIAL_PAGE_SIZE, 100);
    }

    #[test]
    fn worker_payloads_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<WorkerRequest>();
        assert_send::<WorkerResponse>();
        assert_send::<HistoryCursor>();
        assert_send::<GraphState>();
        assert_send::<PagePayload>();
        assert_send::<egui::Context>();
    }

    fn missing_path(suffix: u64) -> String {
        std::env::temp_dir()
            .join(format!(
                "albero-loader-missing-{}-{suffix}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
            .display()
            .to_string()
    }

    #[test]
    fn background_worker_returns_missing_path_error() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let loader = HistoryLoader::new(sender, egui::Context::default());
        let request = WorkerRequest {
            generation: 3,
            request_id: 9,
            kind: WorkerRequestKind::First {
                path: missing_path(1),
            },
        };
        loader.submit(request);
        let response = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("worker response");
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
        let (sender, receiver) = std::sync::mpsc::channel();
        let loader = HistoryLoader::new(sender, egui::Context::default());
        for id in 1..=64u64 {
            loader.submit(WorkerRequest {
                generation: id,
                request_id: id,
                kind: WorkerRequestKind::First {
                    path: missing_path(id),
                },
            });
        }

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut saw_latest = false;
        while std::time::Instant::now() < deadline {
            match receiver.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(response) => {
                    if response.request_id == 64 {
                        assert_eq!(response.generation, 64);
                        saw_latest = true;
                        break;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(saw_latest, "latest request did not complete");
    }

    #[test]
    fn scheduler_preserves_pagination_and_bounds_pending_slots() {
        let shared = SharedState::default();
        let first = |generation, request_id| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::First {
                path: "repo".to_owned(),
            },
        };
        let more = |generation, request_id| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::More {
                path: "repo".to_owned(),
                cursor: HistoryCursor::test_token("cursor"),
                graph_state: GraphState::new(),
            },
        };
        let changes = |generation, request_id, commit: &str| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::CommitChanges {
                path: "repo".to_owned(),
                commit_id: commit.to_owned(),
                parent_index: None,
            },
        };
        let diff = |generation, request_id, file: &str| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::FileDiff {
                path: "repo".to_owned(),
                commit_id: "commit".to_owned(),
                parent_index: None,
                file_path: file.as_bytes().to_vec(),
            },
        };

        shared.submit_request(first(1, 1));
        {
            let mut pending = shared.pending.lock().unwrap();
            let mut fair = FairCursor::default();
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 1);
        }

        shared.submit_request(more(1, 2));
        shared.submit_request(changes(1, 3, "old"));
        shared.submit_request(diff(1, 4, "old.txt"));
        shared.submit_request(changes(1, 5, "new"));
        shared.submit_request(changes(1, 6, "newer"));
        shared.submit_request(diff(1, 7, "newer.txt"));
        shared.submit_request(diff(1, 8, "latest.txt"));

        {
            let mut pending = shared.pending.lock().unwrap();
            let mut fair = FairCursor::default();
            assert_eq!(pending.pagination.as_ref().unwrap().request_id, 2);
            assert_eq!(pending.commit_changes.as_ref().unwrap().request_id, 6);
            assert_eq!(pending.file_diff.as_ref().unwrap().request_id, 8);
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 2);
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 6);
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 8);
            assert!(pending.take_next(&mut fair).is_none());
        }

        shared.submit_request(more(1, 9));
        shared.submit_request(changes(1, 10, "old"));
        shared.submit_request(diff(1, 11, "old.txt"));
        shared.submit_request(first(2, 12));
        {
            let mut pending = shared.pending.lock().unwrap();
            let mut fair = FairCursor::default();
            assert_eq!(pending.take_next(&mut fair).unwrap().request_id, 12);
            assert!(pending.take_next(&mut fair).is_none());
        }
        assert!(!shared.is_current(1, 9, RequestCategory::Pagination));
        assert!(!shared.is_current(1, 10, RequestCategory::CommitChanges));
        assert!(!shared.is_current(1, 11, RequestCategory::FileDiff));
        assert!(shared.is_current(2, 12, RequestCategory::Lifecycle));
    }

    #[test]
    fn continuous_pagination_and_inspector_traffic_are_fair() {
        let shared = SharedState::default();
        let first = |generation, request_id| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::First {
                path: "repo".to_owned(),
            },
        };
        let more = |generation, request_id| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::More {
                path: "repo".to_owned(),
                cursor: HistoryCursor::test_token("cursor"),
                graph_state: GraphState::new(),
            },
        };
        let changes = |generation, request_id, commit: &str| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::CommitChanges {
                path: "repo".to_owned(),
                commit_id: commit.to_owned(),
                parent_index: None,
            },
        };
        let diff = |generation, request_id, file: &str| WorkerRequest {
            generation,
            request_id,
            kind: WorkerRequestKind::FileDiff {
                path: "repo".to_owned(),
                commit_id: "commit".to_owned(),
                parent_index: None,
                file_path: file.as_bytes().to_vec(),
            },
        };
        let take = |shared: &SharedState, fair: &mut FairCursor| -> Option<WorkerRequest> {
            let mut pending = shared.pending.lock().unwrap();
            pending.take_next(fair)
        };

        shared.submit_request(first(1, 1));
        let mut fair = FairCursor::default();
        assert_eq!(take(&shared, &mut fair).unwrap().request_id, 1);

        let mut sequence = Vec::new();
        for round in 0..9u64 {
            shared.submit_request(more(1, 100 + round));
            shared.submit_request(changes(1, 200 + round, "commit"));
            shared.submit_request(diff(1, 300 + round, "file.txt"));
            let taken = take(&shared, &mut fair).unwrap();
            sequence.push(match &taken.kind {
                WorkerRequestKind::More { .. } => 'P',
                WorkerRequestKind::CommitChanges { .. } => 'C',
                WorkerRequestKind::FileDiff { .. } => 'D',
                other => panic!("unexpected request {other:?}"),
            });
        }
        assert_eq!(sequence, vec!['P', 'C', 'D', 'P', 'C', 'D', 'P', 'C', 'D']);

        // Repeated selection changes cannot starve pending pagination.
        let mut fair = FairCursor::default();
        let mut kinds = Vec::new();
        for round in 0..6u64 {
            shared.submit_request(changes(1, 400 + round, "commit"));
            shared.submit_request(more(1, 500 + round));
            let taken = take(&shared, &mut fair).unwrap();
            kinds.push(match &taken.kind {
                WorkerRequestKind::More { .. } => 'P',
                WorkerRequestKind::CommitChanges { .. } => 'C',
                other => panic!("unexpected request {other:?}"),
            });
        }
        assert!(kinds.iter().filter(|kind| **kind == 'P').count() >= 3);
        assert!(kinds.iter().filter(|kind| **kind == 'C').count() >= 3);

        // Lifecycle requests remain highest priority regardless of the fair cursor.
        shared.submit_request(more(1, 600));
        shared.submit_request(changes(1, 601, "commit"));
        shared.submit_request(first(2, 700));
        assert!(matches!(
            take(&shared, &mut fair).unwrap().kind,
            WorkerRequestKind::First { .. }
        ));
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
