use std::path::PathBuf;

use crate::git::{
    Branch, Commit, CommitChanges, CompactCommit, DiffComparison, FileDiff, FullHistory, Head,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryInfo {
    pub input_path: String,
    pub worktree: Option<PathBuf>,
    pub git_dir: PathBuf,
    pub is_bare: bool,
    pub head: Head,
    pub branches: Vec<Branch>,
}

impl RepositoryInfo {
    pub fn display_name(&self) -> String {
        let path = self.worktree.as_ref().unwrap_or(&self.git_dir);
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPayload {
    pub repository: RepositoryInfo,
    pub history: FullHistory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadFailure {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome {
    First(Result<HistoryPayload, LoadFailure>),
    Progress(HistoryPayload),
    CommitDetails(Result<Commit, LoadFailure>),
    CommitChanges(Result<CommitChanges, LoadFailure>),
    FileDiff(Result<FileDiff, LoadFailure>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRequestKind {
    First {
        path: String,
    },
    CommitDetails {
        path: String,
        commit_id: String,
    },
    CommitChanges {
        path: String,
        commit_id: String,
        parent_index: Option<usize>,
    },
    FileDiff {
        path: String,
        commit_id: String,
        parent_index: Option<usize>,
        file_path: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerRequest {
    pub generation: u64,
    pub request_id: u64,
    pub kind: WorkerRequestKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerResponse {
    pub generation: u64,
    pub request_id: u64,
    pub outcome: LoadOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadingState {
    Idle,
    Initial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    NotARepository,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorRecovery {
    Retry,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewError {
    pub message: String,
    pub kind: ErrorKind,
    pub recovery: ErrorRecovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FirstLoadMode {
    Open,
}

#[derive(Debug, Clone)]
struct FirstLoadPlan {
    mode: FirstLoadMode,
    path: String,
    previous_head: Option<Head>,
    retained_selection: Option<String>,
    notice_on_success: Option<String>,
}

#[derive(Debug)]
pub struct HistoryState {
    repository: Option<RepositoryInfo>,
    history: Option<FullHistory>,
    selected_commit_id: Option<String>,
    selected_commit: Option<Commit>,
    selected_parent_count: usize,
    selected_parent_index: Option<usize>,
    active_details_request: Option<u64>,
    details_failed_for: Option<String>,
    active_changes_request: Option<u64>,
    changes: Option<CommitChanges>,
    changes_error: Option<ViewError>,
    selected_file_path: Option<Vec<u8>>,
    active_diff_request: Option<u64>,
    diff: Option<FileDiff>,
    diff_error: Option<ViewError>,
    loading: LoadingState,
    error: Option<ViewError>,
    notice: Option<String>,
    generation: u64,
    next_request_id: u64,
    active_first_request: Option<u64>,
    pending_first: Option<FirstLoadPlan>,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryState {
    pub fn new() -> Self {
        Self {
            repository: None,
            history: None,
            selected_commit_id: None,
            selected_commit: None,
            selected_parent_count: 0,
            selected_parent_index: None,
            active_details_request: None,
            details_failed_for: None,
            active_changes_request: None,
            changes: None,
            changes_error: None,
            selected_file_path: None,
            active_diff_request: None,
            diff: None,
            diff_error: None,
            loading: LoadingState::Idle,
            error: None,
            notice: None,
            generation: 0,
            next_request_id: 0,
            active_first_request: None,
            pending_first: None,
        }
    }

    pub fn repository(&self) -> Option<&RepositoryInfo> {
        self.repository.as_ref()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn history(&self) -> Option<&FullHistory> {
        self.history.as_ref()
    }

    pub fn selected_commit_id(&self) -> Option<&str> {
        self.selected_commit_id.as_deref()
    }

    pub fn loading(&self) -> LoadingState {
        self.loading
    }

    pub fn error(&self) -> Option<&ViewError> {
        self.error.as_ref()
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn commit_count(&self) -> usize {
        self.history
            .as_ref()
            .map(|history| history.commits.len())
            .unwrap_or(0)
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        self.selected_commit.as_ref()
    }

    pub fn selected_parent_index(&self) -> Option<usize> {
        self.selected_parent_index
    }

    pub fn changes(&self) -> Option<&CommitChanges> {
        self.changes.as_ref()
    }

    pub fn changes_error(&self) -> Option<&ViewError> {
        self.changes_error.as_ref()
    }

    pub fn is_changes_loading(&self) -> bool {
        self.active_changes_request.is_some()
    }

    pub fn selected_file_path(&self) -> Option<&[u8]> {
        self.selected_file_path.as_deref()
    }

    pub fn diff(&self) -> Option<&FileDiff> {
        self.diff.as_ref()
    }

    pub fn diff_error(&self) -> Option<&ViewError> {
        self.diff_error.as_ref()
    }

    pub fn is_diff_loading(&self) -> bool {
        self.active_diff_request.is_some()
    }

    pub fn select_commit(&mut self, commit_id: &str) -> bool {
        let Some(history) = self.history.as_ref() else {
            return false;
        };
        let Some(index) = find_commit_index(history, commit_id) else {
            return false;
        };
        if self.selected_commit_id.as_deref() == Some(commit_id) {
            return true;
        }
        self.selected_commit_id = Some(commit_id.to_owned());
        self.selected_parent_count = history.commits[index].parent_count as usize;
        self.selected_parent_index = (self.selected_parent_count > 1).then_some(0);
        self.reset_details();
        self.reset_inspector();
        true
    }

    pub fn clear_selection(&mut self) -> bool {
        if self.selected_commit_id.is_none() {
            return false;
        }
        self.selected_commit_id = None;
        self.selected_commit = None;
        self.selected_parent_count = 0;
        self.selected_parent_index = None;
        self.reset_details();
        self.reset_inspector();
        true
    }

    pub fn select_parent(&mut self, parent_index: usize) -> bool {
        if parent_index >= self.selected_parent_count {
            return false;
        }
        if self.selected_parent_index == Some(parent_index) {
            return true;
        }
        self.selected_parent_index = Some(parent_index);
        self.reset_inspector();
        true
    }

    pub fn select_file(&mut self, path: &[u8]) -> bool {
        let Some(changes) = self.changes.as_ref() else {
            return false;
        };
        if !changes.files.iter().any(|file| file.path == path) {
            return false;
        }
        if self.selected_file_path.as_deref() == Some(path) {
            return true;
        }
        self.selected_file_path = Some(path.to_vec());
        self.diff = None;
        self.diff_error = None;
        self.active_diff_request = None;
        true
    }

    pub fn request_selected_commit_details(&mut self) -> Option<WorkerRequest> {
        let path = self.repository.as_ref()?.input_path.clone();
        let commit_id = self.selected_commit_id.clone()?;
        if self
            .selected_commit
            .as_ref()
            .is_some_and(|commit| commit.id == commit_id)
        {
            return None;
        }
        if self.active_details_request.is_some()
            || self.details_failed_for.as_deref() == Some(commit_id.as_str())
        {
            return None;
        }
        let request_id = self.next_request_id();
        self.active_details_request = Some(request_id);
        Some(WorkerRequest {
            generation: self.generation,
            request_id,
            kind: WorkerRequestKind::CommitDetails { path, commit_id },
        })
    }

    pub fn request_selected_changes(&mut self) -> Option<WorkerRequest> {
        let path = self.repository.as_ref()?.input_path.clone();
        let commit_id = self.selected_commit_id.clone()?;
        let parent_index = if self.selected_parent_count > 1 {
            self.selected_parent_index.or(Some(0))
        } else {
            None
        };
        if self.active_changes_request.is_some() || self.changes_error.is_some() {
            return None;
        }
        if self
            .changes
            .as_ref()
            .is_some_and(|changes| changes_matches(changes, &commit_id, parent_index))
        {
            return None;
        }
        let request_id = self.next_request_id();
        self.active_changes_request = Some(request_id);
        Some(WorkerRequest {
            generation: self.generation,
            request_id,
            kind: WorkerRequestKind::CommitChanges {
                path,
                commit_id,
                parent_index,
            },
        })
    }

    pub fn request_selected_file_diff(&mut self) -> Option<WorkerRequest> {
        let path = self.repository.as_ref()?.input_path.clone();
        let commit_id = self.selected_commit_id.clone()?;
        let file_path = self.selected_file_path.clone()?;
        let parent_index = if self.selected_parent_count > 1 {
            self.selected_parent_index.or(Some(0))
        } else {
            None
        };
        let expected_parent = if self.selected_parent_count == 0 {
            None
        } else {
            Some(parent_index.unwrap_or(0))
        };
        if self.active_diff_request.is_some() || self.diff_error.is_some() {
            return None;
        }
        if self.diff.as_ref().is_some_and(|diff| {
            diff.commit_id == commit_id
                && diff.path == file_path
                && diff.parent_index == expected_parent
        }) {
            return None;
        }
        let request_id = self.next_request_id();
        self.active_diff_request = Some(request_id);
        Some(WorkerRequest {
            generation: self.generation,
            request_id,
            kind: WorkerRequestKind::FileDiff {
                path,
                commit_id,
                parent_index,
                file_path,
            },
        })
    }

    pub fn retry_changes(&mut self) -> Option<WorkerRequest> {
        self.changes_error.take()?;
        self.active_changes_request = None;
        self.changes = None;
        self.request_selected_changes()
    }

    pub fn retry_diff(&mut self) -> Option<WorkerRequest> {
        self.diff_error.take()?;
        self.active_diff_request = None;
        self.diff = None;
        self.request_selected_file_diff()
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    pub fn start_open(&mut self, path: &str) -> Option<WorkerRequest> {
        let path = path.trim();
        self.generation = self.generation.wrapping_add(1);
        self.repository = None;
        self.pending_first = None;
        self.active_first_request = None;
        self.loading = LoadingState::Idle;
        self.error = None;
        self.notice = None;
        self.reset_history();

        if path.is_empty() {
            self.error = Some(ViewError {
                message: "enter a repository path".to_owned(),
                kind: ErrorKind::Failed,
                recovery: ErrorRecovery::None,
            });
            return None;
        }

        let plan = FirstLoadPlan {
            mode: FirstLoadMode::Open,
            path: path.to_owned(),
            previous_head: None,
            retained_selection: None,
            notice_on_success: None,
        };
        Some(self.begin_first_load(plan))
    }

    pub fn retry(&mut self) -> Option<WorkerRequest> {
        let error = self.error.as_ref()?;
        if error.recovery != ErrorRecovery::Retry {
            return None;
        }
        if let Some(plan) = self.pending_first.clone() {
            return Some(self.begin_first_load(plan));
        }
        None
    }

    pub fn apply_response(&mut self, response: WorkerResponse) -> Option<WorkerRequest> {
        if response.generation != self.generation {
            return None;
        }
        match response.outcome {
            LoadOutcome::Progress(payload) => {
                if self.active_first_request != Some(response.request_id) {
                    return None;
                }
                self.apply_progress(payload);
                None
            }
            LoadOutcome::First(outcome) => {
                if self.active_first_request != Some(response.request_id) {
                    return None;
                }
                self.active_first_request = None;
                self.loading = LoadingState::Idle;
                match outcome {
                    Ok(payload) => self.apply_first_history(payload),
                    Err(failure) => self.apply_first_error(failure),
                }
                None
            }
            LoadOutcome::CommitDetails(outcome) => {
                if self.active_details_request != Some(response.request_id) {
                    return None;
                }
                self.active_details_request = None;
                match outcome {
                    Ok(commit) => {
                        if self.selected_commit_id.as_deref() == Some(commit.id.as_str()) {
                            self.selected_commit = Some(commit);
                            self.details_failed_for = None;
                        }
                    }
                    Err(_) => {
                        self.details_failed_for = self.selected_commit_id.clone();
                    }
                }
                None
            }
            LoadOutcome::CommitChanges(outcome) => {
                if self.active_changes_request != Some(response.request_id) {
                    return None;
                }
                self.active_changes_request = None;
                match outcome {
                    Ok(changes) => {
                        self.changes = Some(changes);
                        self.changes_error = None;
                    }
                    Err(failure) => {
                        self.changes = None;
                        self.changes_error = Some(ViewError {
                            message: failure.message,
                            kind: failure.kind,
                            recovery: ErrorRecovery::Retry,
                        });
                    }
                }
                None
            }
            LoadOutcome::FileDiff(outcome) => {
                if self.active_diff_request != Some(response.request_id) {
                    return None;
                }
                self.active_diff_request = None;
                match outcome {
                    Ok(diff) => {
                        self.diff = Some(diff);
                        self.diff_error = None;
                    }
                    Err(failure) => {
                        self.diff = None;
                        self.diff_error = Some(ViewError {
                            message: failure.message,
                            kind: failure.kind,
                            recovery: ErrorRecovery::Retry,
                        });
                    }
                }
                None
            }
        }
    }

    fn begin_first_load(&mut self, plan: FirstLoadPlan) -> WorkerRequest {
        self.generation = self.generation.wrapping_add(1);
        self.reset_history();
        self.error = None;
        self.notice = None;
        self.loading = LoadingState::Initial;
        self.pending_first = Some(plan.clone());

        let request_id = self.next_request_id();
        self.active_first_request = Some(request_id);

        WorkerRequest {
            generation: self.generation,
            request_id,
            kind: WorkerRequestKind::First { path: plan.path },
        }
    }

    fn next_request_id(&mut self) -> u64 {
        self.next_request_id = self.next_request_id.wrapping_add(1);
        self.next_request_id
    }

    fn reset_history(&mut self) {
        self.history = None;
        self.selected_commit_id = None;
        self.selected_commit = None;
        self.selected_parent_count = 0;
        self.selected_parent_index = None;
        self.reset_details();
        self.reset_inspector();
    }

    fn reset_details(&mut self) {
        self.selected_commit = None;
        self.active_details_request = None;
        self.details_failed_for = None;
    }

    fn reset_inspector(&mut self) {
        self.changes = None;
        self.changes_error = None;
        self.active_changes_request = None;
        self.selected_file_path = None;
        self.diff = None;
        self.diff_error = None;
        self.active_diff_request = None;
    }

    fn apply_progress(&mut self, payload: HistoryPayload) {
        let plan = self.pending_first.clone();
        let retained = plan
            .as_ref()
            .and_then(|plan| plan.retained_selection.as_deref())
            .filter(|commit_id| history_has_commit(&payload.history, commit_id))
            .map(ToOwned::to_owned);
        let old_selected = self
            .selected_commit_id
            .clone()
            .filter(|commit_id| history_has_commit(&payload.history, commit_id));
        let head_id = head_commit_id(&payload.repository.head).map(ToOwned::to_owned);
        let fallback = payload
            .history
            .commits
            .first()
            .map(|commit| commit.id.to_string());
        let selected = old_selected
            .or(retained)
            .or_else(|| head_id.filter(|id| history_has_commit(&payload.history, id)))
            .or(fallback);
        self.repository = Some(payload.repository);
        self.history = Some(payload.history);
        self.error = None;
        self.select_after_history_update(selected);
    }

    fn apply_first_history(&mut self, payload: HistoryPayload) {
        let plan = self.pending_first.take();
        let mut notice = plan
            .as_ref()
            .and_then(|plan| plan.notice_on_success.clone());
        if notice.is_none()
            && let Some(plan) = &plan
            && plan.mode != FirstLoadMode::Open
            && plan.previous_head.as_ref() != Some(&payload.repository.head)
        {
            notice =
                Some("Repository HEAD changed; history reloaded from newest commit.".to_owned());
        }
        let retained = plan
            .as_ref()
            .and_then(|plan| plan.retained_selection.as_deref())
            .filter(|commit_id| history_has_commit(&payload.history, commit_id))
            .map(ToOwned::to_owned);
        let old_selected = self
            .selected_commit_id
            .clone()
            .filter(|commit_id| history_has_commit(&payload.history, commit_id));
        let head_id = head_commit_id(&payload.repository.head).map(ToOwned::to_owned);
        let fallback = payload
            .history
            .commits
            .first()
            .map(|commit| commit.id.to_string());
        let selected = retained
            .or(old_selected)
            .or_else(|| head_id.filter(|id| history_has_commit(&payload.history, id)))
            .or(fallback);
        self.repository = Some(payload.repository);
        self.history = Some(payload.history);
        self.error = None;
        self.notice = notice;
        self.select_after_history_update(selected);
    }

    fn select_after_history_update(&mut self, selected: Option<String>) {
        if self.selected_commit_id == selected {
            return;
        }
        self.selected_commit_id = selected;
        self.selected_parent_count = self
            .selected_commit_id
            .as_deref()
            .and_then(|id| {
                let history = self.history.as_ref()?;
                let index = find_commit_index(history, id)?;
                Some(history.commits[index].parent_count as usize)
            })
            .unwrap_or(0);
        self.selected_parent_index = (self.selected_parent_count > 1).then_some(0);
        self.reset_details();
        self.reset_inspector();
    }

    fn apply_first_error(&mut self, failure: LoadFailure) {
        let is_startup_outside_repository = failure.kind == ErrorKind::NotARepository
            && self
                .pending_first
                .as_ref()
                .is_some_and(|plan| plan.mode == FirstLoadMode::Open);
        if is_startup_outside_repository {
            self.pending_first = None;
            self.error = None;
            self.repository = None;
            self.notice = None;
            return;
        }
        self.error = Some(ViewError {
            message: failure.message,
            kind: failure.kind,
            recovery: ErrorRecovery::Retry,
        });
    }
}

fn head_commit_id(head: &Head) -> Option<&str> {
    match head {
        Head::Branch { commit, .. } | Head::Detached { commit } => Some(commit),
        Head::Unborn { .. } => None,
    }
}

fn find_commit<'a>(
    history: &'a FullHistory,
    commit_id: &str,
) -> Option<(usize, &'a CompactCommit)> {
    let id = gix::ObjectId::from_hex(commit_id.as_bytes()).ok()?;
    history
        .commits
        .iter()
        .enumerate()
        .find(|(_, commit)| commit.id == id)
}

fn find_commit_index(history: &FullHistory, commit_id: &str) -> Option<usize> {
    find_commit(history, commit_id).map(|(index, _)| index)
}

fn history_has_commit(history: &FullHistory, commit_id: &str) -> bool {
    find_commit_index(history, commit_id).is_some()
}

fn changes_matches(changes: &CommitChanges, commit_id: &str, parent_index: Option<usize>) -> bool {
    if changes.commit_id != commit_id {
        return false;
    }
    match (&changes.comparison, parent_index) {
        (DiffComparison::RootAgainstEmptyTree, None) => true,
        (DiffComparison::Parent { index, .. }, Some(selected)) => *index == selected,
        (DiffComparison::Parent { index, .. }, None) => *index == 0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gix::ObjectId;

    use super::*;
    use crate::git::{Branch, BranchKind, CompactCommit, FullHistory};

    fn oid(byte: u8) -> ObjectId {
        ObjectId::from_hex(format!("{:040x}", byte).as_bytes()).unwrap()
    }

    fn commit(byte: u8, first_parent: u32, parent_count: u16) -> CompactCommit {
        CompactCommit {
            id: oid(byte),
            time: byte as i64,
            author: 0,
            first_parent,
            parent_count,
        }
    }

    fn repository_info(head: &str) -> RepositoryInfo {
        RepositoryInfo {
            input_path: "repo".to_owned(),
            worktree: Some(PathBuf::from("repo")),
            git_dir: PathBuf::from("repo/.git"),
            is_bare: false,
            head: Head::Branch {
                name: "main".to_owned(),
                commit: head.to_owned(),
            },
            branches: vec![Branch {
                name: "main".to_owned(),
                kind: BranchKind::Local,
                commit: head.to_owned(),
            }],
        }
    }

    fn history(commits: Vec<CompactCommit>, parents: Vec<u32>) -> FullHistory {
        FullHistory {
            commits,
            parents,
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        }
    }

    fn first_response(request: &WorkerRequest, payload: HistoryPayload) -> WorkerResponse {
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Ok(payload)),
        }
    }

    fn loaded_state() -> HistoryState {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let head = oid(1).to_string();
        let payload = HistoryPayload {
            repository: repository_info(&head),
            history: history(
                vec![commit(1, 0, 2), commit(2, 2, 0), commit(3, 2, 0)],
                vec![1, 2],
            ),
        };
        state.apply_response(first_response(&request, payload));
        state
    }

    #[test]
    fn initial_load_selects_head_and_details_are_lazy() {
        let mut state = loaded_state();
        assert_eq!(state.loading(), LoadingState::Idle);
        assert_eq!(state.commit_count(), 3);
        assert_eq!(
            state.selected_commit_id(),
            Some(oid(1).to_string().as_str())
        );
        assert!(state.selected_commit().is_none());
        assert!(state.changes().is_none());

        let details = state.request_selected_commit_details().unwrap();
        match &details.kind {
            WorkerRequestKind::CommitDetails { path, commit_id } => {
                assert_eq!(path, "repo");
                assert_eq!(commit_id, &oid(1).to_string());
            }
            other => panic!("unexpected request: {other:?}"),
        }
        state.apply_response(WorkerResponse {
            generation: details.generation,
            request_id: details.request_id,
            outcome: LoadOutcome::CommitDetails(Ok(Commit {
                id: oid(1).to_string(),
                author_name: "Author".to_owned(),
                author_email: "author@example.com".to_owned(),
                author_timestamp: 1,
                committer_name: "Author".to_owned(),
                committer_email: "author@example.com".to_owned(),
                timestamp: 1,
                message: "message".to_owned(),
                parent_ids: vec![oid(2).to_string(), oid(3).to_string()],
            })),
        });
        assert_eq!(state.selected_commit().unwrap().message, "message");
    }

    #[test]
    fn progress_updates_partial_history_until_final_load() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        assert_eq!(state.loading(), LoadingState::Initial);
        let head = oid(1).to_string();
        let payload = HistoryPayload {
            repository: repository_info(&head),
            history: history(vec![commit(1, 0, 1)], vec![]),
        };
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::Progress(payload),
        });
        assert_eq!(state.loading(), LoadingState::Initial);
        assert_eq!(state.commit_count(), 1);
        assert_eq!(state.selected_commit_id(), Some(head.as_str()));

        let final_payload = HistoryPayload {
            repository: repository_info(&head),
            history: history(vec![commit(1, 0, 1), commit(2, 1, 0)], vec![1]),
        };
        state.apply_response(first_response(&request, final_payload));
        assert_eq!(state.loading(), LoadingState::Idle);
        assert_eq!(state.commit_count(), 2);
    }

    #[test]
    fn changes_and_diff_requests_are_lazy_and_ignore_stale_responses() {
        let mut state = loaded_state();
        let request = state.request_selected_changes().unwrap();
        match &request.kind {
            WorkerRequestKind::CommitChanges {
                commit_id,
                parent_index,
                ..
            } => {
                assert_eq!(commit_id, &oid(1).to_string());
                assert_eq!(*parent_index, Some(0));
            }
            other => panic!("unexpected request: {other:?}"),
        }
        assert!(state.is_changes_loading());
        assert!(state.request_selected_commit_details().is_some());

        assert!(state.select_commit(&oid(2).to_string()));
        assert!(state.changes().is_none());
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::CommitChanges(Err(LoadFailure {
                kind: ErrorKind::Failed,
                message: "stale".to_owned(),
            })),
        });
        assert!(state.changes_error().is_none());
    }

    #[test]
    fn startup_outside_repository_and_retry_flow() {
        let mut state = HistoryState::new();
        let request = state.start_open("outside").unwrap();
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Err(LoadFailure {
                kind: ErrorKind::NotARepository,
                message: "not a Git repository".to_owned(),
            })),
        });
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.repository().is_none());
        assert!(state.error().is_none());
        assert!(state.selected_commit_id().is_none());

        let request = state.start_open("repo").unwrap();
        state.apply_response(WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Err(LoadFailure {
                kind: ErrorKind::Failed,
                message: "read failed".to_owned(),
            })),
        });
        assert!(state.error().is_some());
        let retry = state.retry().unwrap();
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(matches!(retry.kind, WorkerRequestKind::First { ref path } if path == "repo"));
    }

    #[test]
    fn empty_repository_has_no_selection() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = HistoryPayload {
            repository: RepositoryInfo {
                input_path: "repo".to_owned(),
                worktree: Some(PathBuf::from("repo")),
                git_dir: PathBuf::from("repo/.git"),
                is_bare: false,
                head: Head::Unborn {
                    branch: "main".to_owned(),
                },
                branches: Vec::new(),
            },
            history: history(Vec::new(), Vec::new()),
        };
        state.apply_response(first_response(&request, payload));
        assert_eq!(state.loading(), LoadingState::Idle);
        assert_eq!(state.commit_count(), 0);
        assert!(state.selected_commit_id().is_none());
    }
}
