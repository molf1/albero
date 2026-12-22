use std::path::PathBuf;

use crate::git::{
    Branch, Commit, CommitChanges, DiffComparison, FileDiff, GraphPage, GraphState, Head,
    HistoryCursor,
};

pub const INITIAL_PAGE_SIZE: usize = 100;
pub const NEXT_PAGE_SIZE: usize = 100;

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
pub struct PagePayload {
    pub graph_page: GraphPage,
    pub next_cursor: Option<HistoryCursor>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstPagePayload {
    pub repository: RepositoryInfo,
    pub page: PagePayload,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadFailure {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome {
    First(Result<FirstPagePayload, LoadFailure>),
    More(Result<PagePayload, LoadFailure>),
    CommitChanges(Result<CommitChanges, LoadFailure>),
    FileDiff(Result<FileDiff, LoadFailure>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRequestKind {
    First {
        path: String,
    },
    More {
        path: String,
        cursor: HistoryCursor,
        graph_state: GraphState,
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
    More,
}

impl LoadingState {
    pub fn is_loading(self) -> bool {
        self != Self::Idle
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    InvalidCursor,
    IncompatibleCursor,
    NotARepository,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorRecovery {
    Retry,
    RestartHistory,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewError {
    pub message: String,
    pub kind: ErrorKind,
    pub recovery: ErrorRecovery,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FirstLoadMode {
    Open,
    Refresh,
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveKind {
    First,
    More,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveRequest {
    id: u64,
    kind: ActiveKind,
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
    cursor: Option<HistoryCursor>,
    graph_state: GraphState,
    pages: Vec<GraphPage>,
    selected_commit_id: Option<String>,
    selected_parent_index: Option<usize>,
    active_changes_request: Option<u64>,
    changes: Option<CommitChanges>,
    changes_error: Option<ViewError>,
    selected_file_path: Option<Vec<u8>>,
    active_diff_request: Option<u64>,
    diff: Option<FileDiff>,
    diff_error: Option<ViewError>,
    loading: LoadingState,
    end_of_history: bool,
    error: Option<ViewError>,
    notice: Option<String>,
    generation: u64,
    next_request_id: u64,
    active_request: Option<ActiveRequest>,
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
            cursor: None,
            graph_state: GraphState::new(),
            pages: Vec::new(),
            selected_commit_id: None,
            selected_parent_index: None,
            active_changes_request: None,
            changes: None,
            changes_error: None,
            selected_file_path: None,
            active_diff_request: None,
            diff: None,
            diff_error: None,
            loading: LoadingState::Idle,
            end_of_history: false,
            error: None,
            notice: None,
            generation: 0,
            next_request_id: 0,
            active_request: None,
            pending_first: None,
        }
    }

    pub fn repository(&self) -> Option<&RepositoryInfo> {
        self.repository.as_ref()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    #[allow(dead_code)]
    pub fn cursor(&self) -> Option<&HistoryCursor> {
        self.cursor.as_ref()
    }

    pub fn graph_state(&self) -> &GraphState {
        &self.graph_state
    }

    pub fn pages(&self) -> &[GraphPage] {
        &self.pages
    }

    pub fn selected_commit_id(&self) -> Option<&str> {
        self.selected_commit_id.as_deref()
    }

    pub fn loading(&self) -> LoadingState {
        self.loading
    }

    #[allow(dead_code)]
    pub fn is_loading(&self) -> bool {
        self.loading.is_loading()
    }

    pub fn end_of_history(&self) -> bool {
        self.end_of_history
    }

    pub fn error(&self) -> Option<&ViewError> {
        self.error.as_ref()
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn commit_count(&self) -> usize {
        self.pages
            .last()
            .and_then(|page| page.rows.last())
            .map(|row| row.row + 1)
            .unwrap_or(0)
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        let selected = self.selected_commit_id.as_deref()?;
        self.commit_by_id(selected)
    }

    pub fn commit_by_id(&self, commit_id: &str) -> Option<&Commit> {
        self.pages
            .iter()
            .flat_map(|page| page.rows.iter())
            .find(|row| row.commit.id == commit_id)
            .map(|row| &row.commit)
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
        if self.commit_by_id(commit_id).is_none() {
            return false;
        }
        if self.selected_commit_id.as_deref() == Some(commit_id) {
            return true;
        }
        self.selected_commit_id = Some(commit_id.to_owned());
        self.reset_inspector();
        self.selected_parent_index = self.selected_commit().and_then(default_parent_selection);
        true
    }

    pub fn clear_selection(&mut self) -> bool {
        if self.selected_commit_id.is_none() {
            return false;
        }
        self.selected_commit_id = None;
        self.selected_parent_index = None;
        self.reset_inspector();
        true
    }

    pub fn select_parent(&mut self, parent_index: usize) -> bool {
        let parent_count = match self.selected_commit() {
            Some(commit) => commit.parent_ids.len(),
            None => return false,
        };
        if parent_index >= parent_count {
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

    pub fn request_selected_changes(&mut self) -> Option<WorkerRequest> {
        let path = self.repository.as_ref()?.input_path.clone();
        let commit = self.selected_commit()?;
        let commit_id = commit.id.clone();
        let parent_index = if commit.parent_ids.len() > 1 {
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
        let commit = self.selected_commit()?;
        let commit_id = commit.id.clone();
        let file_path = self.selected_file_path.clone()?;
        let parent_index = if commit.parent_ids.len() > 1 {
            self.selected_parent_index.or(Some(0))
        } else {
            None
        };
        let expected_parent = if commit.parent_ids.is_empty() {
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
        self.active_request = None;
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

    #[allow(dead_code)]
    pub fn refresh(&mut self) -> Option<WorkerRequest> {
        let repo = self.repository.as_ref()?;
        let plan = FirstLoadPlan {
            mode: FirstLoadMode::Refresh,
            path: repo.input_path.clone(),
            previous_head: Some(repo.head.clone()),
            retained_selection: self.selected_commit_id.clone(),
            notice_on_success: None,
        };
        Some(self.begin_first_load(plan))
    }

    pub fn restart_history(&mut self) -> Option<WorkerRequest> {
        let repo = self.repository.as_ref()?;
        let plan = FirstLoadPlan {
            mode: FirstLoadMode::Restart,
            path: repo.input_path.clone(),
            previous_head: Some(repo.head.clone()),
            retained_selection: self.selected_commit_id.clone(),
            notice_on_success: None,
        };
        Some(self.begin_first_load(plan))
    }

    pub fn request_next_page(&mut self) -> Option<WorkerRequest> {
        if self.error.is_some() {
            return None;
        }
        self.build_next_page_request()
    }

    pub fn retry(&mut self) -> Option<WorkerRequest> {
        let error = self.error.as_ref()?;
        if error.recovery != ErrorRecovery::Retry {
            return None;
        }
        if let Some(plan) = self.pending_first.clone() {
            return Some(self.begin_first_load(plan));
        }
        self.error = None;
        self.build_next_page_request()
    }

    pub fn apply_response(&mut self, response: WorkerResponse) -> Option<WorkerRequest> {
        if response.generation != self.generation {
            return None;
        }
        match response.outcome {
            LoadOutcome::First(outcome) => {
                let active = self.active_request.as_ref()?;
                if active.id != response.request_id || active.kind != ActiveKind::First {
                    return None;
                }
                self.active_request = None;
                self.loading = LoadingState::Idle;
                match outcome {
                    Ok(payload) => self.apply_first_page(payload),
                    Err(failure) => self.apply_first_error(failure),
                }
                None
            }
            LoadOutcome::More(outcome) => {
                let active = self.active_request.as_ref()?;
                if active.id != response.request_id || active.kind != ActiveKind::More {
                    return None;
                }
                self.active_request = None;
                self.loading = LoadingState::Idle;
                match outcome {
                    Ok(payload) => {
                        self.apply_next_page(payload);
                        None
                    }
                    Err(failure) => self.apply_next_page_error(failure),
                }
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
        self.active_request = Some(ActiveRequest {
            id: request_id,
            kind: ActiveKind::First,
        });

        WorkerRequest {
            generation: self.generation,
            request_id,
            kind: WorkerRequestKind::First { path: plan.path },
        }
    }

    fn build_next_page_request(&mut self) -> Option<WorkerRequest> {
        if self.active_request.is_some() || self.loading.is_loading() {
            return None;
        }
        if self.end_of_history || self.error.is_some() {
            return None;
        }
        if self.pages.is_empty() {
            return None;
        }
        let path = self.repository.as_ref()?.input_path.clone();
        let cursor = self.cursor.clone()?;
        let request_id = self.next_request_id();
        self.active_request = Some(ActiveRequest {
            id: request_id,
            kind: ActiveKind::More,
        });
        self.loading = LoadingState::More;
        Some(WorkerRequest {
            generation: self.generation,
            request_id,
            kind: WorkerRequestKind::More {
                path,
                cursor,
                graph_state: self.graph_state.clone(),
            },
        })
    }

    fn next_request_id(&mut self) -> u64 {
        self.next_request_id = self.next_request_id.wrapping_add(1);
        self.next_request_id
    }

    fn reset_history(&mut self) {
        self.cursor = None;
        self.graph_state = GraphState::new();
        self.pages.clear();
        self.selected_commit_id = None;
        self.end_of_history = false;
        self.reset_inspector();
        self.selected_parent_index = None;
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

    fn apply_first_page(&mut self, payload: FirstPagePayload) {
        let plan = self.pending_first.take();
        let mut notice = plan
            .as_ref()
            .and_then(|plan| plan.notice_on_success.clone());
        if notice.is_none() {
            if let Some(plan) = &plan {
                if plan.mode != FirstLoadMode::Open
                    && plan.previous_head.as_ref() != Some(&payload.repository.head)
                {
                    notice = Some(
                        "Repository HEAD changed; history reloaded from newest commit.".to_owned(),
                    );
                }
            }
        }

        let has_more = payload.page.has_more && payload.page.next_cursor.is_some();
        let retained = plan
            .as_ref()
            .and_then(|plan| plan.retained_selection.as_deref())
            .filter(|commit_id| graph_page_has_commit(&payload.page.graph_page, commit_id))
            .map(ToOwned::to_owned);

        self.repository = Some(payload.repository);
        self.error = None;
        self.notice = notice;

        if payload.page.graph_page.rows.is_empty() {
            self.pages.clear();
            self.cursor = None;
            self.graph_state = GraphState::new();
            self.selected_commit_id = None;
            self.end_of_history = true;
            return;
        }

        let first_commit_id = payload.page.graph_page.rows[0].commit.id.clone();
        let selected_commit_id = retained.or(Some(first_commit_id));
        let selected_parent_index = selected_commit_id
            .as_deref()
            .and_then(|selected| {
                payload
                    .page
                    .graph_page
                    .rows
                    .iter()
                    .find(|row| row.commit.id == selected)
            })
            .and_then(|row| default_parent_selection(&row.commit));
        self.selected_commit_id = selected_commit_id;
        self.selected_parent_index = selected_parent_index;
        self.end_of_history = !has_more;
        self.cursor = if has_more {
            payload.page.next_cursor
        } else {
            None
        };
        let mut graph_page = payload.page.graph_page;
        self.graph_state = std::mem::take(&mut graph_page.continuation);
        self.pages = vec![graph_page];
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

    fn apply_next_page(&mut self, payload: PagePayload) {
        let has_more = payload.has_more && payload.next_cursor.is_some();
        self.error = None;
        self.end_of_history = !has_more;
        self.cursor = if has_more { payload.next_cursor } else { None };
        if payload.graph_page.rows.is_empty() {
            self.cursor = None;
            self.end_of_history = true;
            return;
        }
        let mut graph_page = payload.graph_page;
        self.graph_state = std::mem::take(&mut graph_page.continuation);
        self.pages.push(graph_page);
    }

    fn apply_next_page_error(&mut self, failure: LoadFailure) -> Option<WorkerRequest> {
        match failure.kind {
            ErrorKind::IncompatibleCursor => {
                let repo = self.repository.as_ref()?;
                let plan = FirstLoadPlan {
                    mode: FirstLoadMode::Restart,
                    path: repo.input_path.clone(),
                    previous_head: Some(repo.head.clone()),
                    retained_selection: self.selected_commit_id.clone(),
                    notice_on_success: Some(
                        "Repository history changed; restarted from newest commit.".to_owned(),
                    ),
                };
                Some(self.begin_first_load(plan))
            }
            ErrorKind::InvalidCursor => {
                self.error = Some(ViewError {
                    message: failure.message,
                    kind: ErrorKind::InvalidCursor,
                    recovery: ErrorRecovery::RestartHistory,
                });
                None
            }
            ErrorKind::Failed => {
                self.error = Some(ViewError {
                    message: failure.message,
                    kind: ErrorKind::Failed,
                    recovery: ErrorRecovery::Retry,
                });
                None
            }
            ErrorKind::NotARepository => {
                self.error = Some(ViewError {
                    message: failure.message,
                    kind: ErrorKind::NotARepository,
                    recovery: ErrorRecovery::Retry,
                });
                None
            }
        }
    }
}

fn default_parent_selection(commit: &Commit) -> Option<usize> {
    (commit.parent_ids.len() > 1).then_some(0)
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

fn graph_page_has_commit(page: &GraphPage, commit_id: &str) -> bool {
    page.rows.iter().any(|row| row.commit.id == commit_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{ChangedFile, DiffContent, FileChangeKind, GraphState, TextDiff};

    fn commit(id: &str, parents: &[&str], timestamp: i64) -> Commit {
        Commit {
            id: id.to_owned(),
            author_name: "Author".to_owned(),
            author_email: "author@example.com".to_owned(),
            author_timestamp: timestamp,
            committer_name: "Committer".to_owned(),
            committer_email: "committer@example.com".to_owned(),
            timestamp,
            message: format!("commit {id}\n\nbody"),
            parent_ids: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    fn repository_info(path: &str, head_id: Option<&str>) -> RepositoryInfo {
        RepositoryInfo {
            input_path: path.to_owned(),
            worktree: Some(PathBuf::from(path)),
            git_dir: PathBuf::from(path).join(".git"),
            is_bare: false,
            head: match head_id {
                Some(commit_id) => Head::Branch {
                    name: "main".to_owned(),
                    commit: commit_id.to_owned(),
                },
                None => Head::Unborn {
                    branch: "main".to_owned(),
                },
            },
            branches: Vec::new(),
        }
    }

    fn first_payload(
        repository: RepositoryInfo,
        commits: Vec<Commit>,
        cursor: Option<&str>,
    ) -> FirstPagePayload {
        let mut graph_state = GraphState::new();
        let graph_page = graph_state.layout_page(commits);
        FirstPagePayload {
            repository,
            page: PagePayload {
                graph_page,
                next_cursor: cursor.map(HistoryCursor::test_token),
                has_more: cursor.is_some(),
            },
        }
    }

    fn first_response(request: &WorkerRequest, payload: FirstPagePayload) -> WorkerResponse {
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Ok(payload)),
        }
    }

    fn first_failure(request: &WorkerRequest, message: &str) -> WorkerResponse {
        first_failure_kind(request, ErrorKind::Failed, message)
    }

    fn first_failure_kind(
        request: &WorkerRequest,
        kind: ErrorKind,
        message: &str,
    ) -> WorkerResponse {
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::First(Err(LoadFailure {
                kind,
                message: message.to_owned(),
            })),
        }
    }

    fn more_response(
        request: &WorkerRequest,
        commits: Vec<Commit>,
        cursor: Option<&str>,
    ) -> WorkerResponse {
        let WorkerRequestKind::More { graph_state, .. } = &request.kind else {
            panic!("expected More request");
        };
        let mut graph_state = graph_state.clone();
        let graph_page = graph_state.layout_page(commits);
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::More(Ok(PagePayload {
                graph_page,
                next_cursor: cursor.map(HistoryCursor::test_token),
                has_more: cursor.is_some(),
            })),
        }
    }

    fn more_failure(request: &WorkerRequest, kind: ErrorKind, message: &str) -> WorkerResponse {
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::More(Err(LoadFailure {
                kind,
                message: message.to_owned(),
            })),
        }
    }

    #[test]
    fn initial_loading_selects_newest_and_reports_loading_state() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(state.repository().is_none());
        assert!(state.pages().is_empty());
        assert!(matches!(
            request.kind,
            WorkerRequestKind::First { ref path } if path == "repo"
        ));

        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            Some("cursor-1"),
        );
        assert!(
            state
                .apply_response(first_response(&request, payload))
                .is_none()
        );

        assert_eq!(state.loading(), LoadingState::Idle);
        assert_eq!(state.commit_count(), 2);
        assert_eq!(state.pages().len(), 1);
        assert_eq!(state.selected_commit_id(), Some("C2"));
        assert_eq!(state.selected_commit().unwrap().id, "C2");
        assert!(!state.end_of_history());
        assert!(state.cursor().is_some());
        assert!(state.error().is_none());
    }

    #[test]
    fn selection_changes_by_commit_id_and_ignores_unknown_ids() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        state.apply_response(first_response(&request, payload));
        assert_eq!(state.selected_commit_id(), Some("C2"));

        assert!(state.select_commit("C1"));
        assert_eq!(state.selected_commit_id(), Some("C1"));
        assert!(!state.select_commit("missing"));
        assert_eq!(state.selected_commit_id(), Some("C1"));
    }

    #[test]
    fn pagination_preserves_selection_and_prevents_duplicate_requests() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C3")),
            vec![commit("C3", &["C2"], 300)],
            Some("cursor-1"),
        );
        state.apply_response(first_response(&request, payload));
        assert!(state.select_commit("C3"));
        assert_eq!(state.commit_count(), 1);

        let more_request = state.request_next_page().unwrap();
        assert_eq!(state.loading(), LoadingState::More);
        assert!(state.request_next_page().is_none());

        let response = more_response(
            &more_request,
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        state.apply_response(response);
        assert_eq!(state.pages().len(), 2);
        assert_eq!(state.commit_count(), 3);
        assert_eq!(state.selected_commit_id(), Some("C3"));
        assert_eq!(state.selected_commit().unwrap().id, "C3");
        assert!(state.end_of_history());
        assert!(state.cursor().is_none());
        assert!(state.request_next_page().is_none());
    }

    #[test]
    fn repository_switch_resets_session_and_ignores_stale_responses() {
        let mut state = HistoryState::new();
        let request_a = state.start_open("repo-a").unwrap();
        let response_a = first_response(
            &request_a,
            first_payload(
                repository_info("repo-a", Some("A1")),
                vec![commit("A1", &[], 100)],
                Some("cursor-a"),
            ),
        );
        state.apply_response(response_a.clone());
        assert_eq!(state.repository().unwrap().input_path, "repo-a");
        assert_eq!(state.selected_commit_id(), Some("A1"));

        let request_b = state.start_open("repo-b").unwrap();
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(state.repository().is_none());
        assert!(state.pages().is_empty());
        assert!(state.selected_commit_id().is_none());

        assert!(state.apply_response(response_a).is_none());
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(state.repository().is_none());

        state.apply_response(first_response(
            &request_b,
            first_payload(
                repository_info("repo-b", Some("B1")),
                vec![commit("B1", &[], 200)],
                None,
            ),
        ));
        assert_eq!(state.repository().unwrap().input_path, "repo-b");
        assert_eq!(state.selected_commit_id(), Some("B1"));
        assert!(state.end_of_history());
    }

    #[test]
    fn empty_repository_and_first_load_errors_are_recoverable() {
        let mut state = HistoryState::new();
        let request = state.start_open("empty").unwrap();
        let payload = first_payload(repository_info("empty", None), Vec::new(), None);
        state.apply_response(first_response(&request, payload));
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.repository().is_some());
        assert_eq!(state.commit_count(), 0);
        assert!(state.pages().is_empty());
        assert!(state.selected_commit_id().is_none());
        assert!(state.end_of_history());
        assert!(state.error().is_none());
        assert!(state.request_next_page().is_none());

        let failed_request = state.start_open("missing").unwrap();
        state.apply_response(first_failure(&failed_request, "history read failed"));
        assert!(state.repository().is_none());
        let error = state.error().unwrap();
        assert_eq!(error.recovery, ErrorRecovery::Retry);
        assert_eq!(error.kind, ErrorKind::Failed);
        assert!(state.retry().is_some());
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(state.error().is_none());
    }

    #[test]
    fn read_error_retry_reuses_cursor_and_ignores_stale_request_ids() {
        let mut state = HistoryState::new();
        let first_request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C3")),
            vec![commit("C3", &["C2"], 300)],
            Some("cursor-1"),
        );
        state.apply_response(first_response(&first_request, payload));
        assert!(state.select_commit("C3"));

        let failed_request = state.request_next_page().unwrap();
        state.apply_response(more_failure(
            &failed_request,
            ErrorKind::Failed,
            "temporary read failure",
        ));
        assert!(state.error().is_some());
        assert_eq!(state.error().unwrap().recovery, ErrorRecovery::Retry);
        assert_eq!(state.commit_count(), 1);
        assert_eq!(state.selected_commit_id(), Some("C3"));
        assert!(state.request_next_page().is_none());

        let retry_request = state.retry().unwrap();
        assert_eq!(state.loading(), LoadingState::More);
        assert_ne!(retry_request.request_id, failed_request.request_id);

        let stale = more_response(
            &failed_request,
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        assert!(state.apply_response(stale).is_none());
        assert_eq!(state.loading(), LoadingState::More);
        assert_eq!(state.commit_count(), 1);

        state.apply_response(more_response(
            &retry_request,
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        ));
        assert_eq!(state.commit_count(), 3);
        assert_eq!(state.selected_commit_id(), Some("C3"));
        assert!(state.error().is_none());
        assert!(state.end_of_history());
    }

    #[test]
    fn invalid_cursor_blocks_automatic_loading_and_allows_restart() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200)],
            Some("cursor-1"),
        );
        state.apply_response(first_response(&request, payload));
        assert!(state.select_commit("C2"));

        let more_request = state.request_next_page().unwrap();
        state.apply_response(more_failure(
            &more_request,
            ErrorKind::InvalidCursor,
            "invalid history cursor: bad checksum",
        ));
        let error = state.error().unwrap();
        assert_eq!(error.kind, ErrorKind::InvalidCursor);
        assert_eq!(error.recovery, ErrorRecovery::RestartHistory);
        assert_eq!(state.commit_count(), 1);
        assert_eq!(state.selected_commit_id(), Some("C2"));
        assert!(state.request_next_page().is_none());
        assert!(state.retry().is_none());

        let restart = state.restart_history().unwrap();
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(state.pages().is_empty());
        assert!(state.selected_commit_id().is_none());
        assert!(state.error().is_none());
        assert_eq!(state.notice(), None);

        let new_payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        state.apply_response(first_response(&restart, new_payload));
        assert_eq!(state.commit_count(), 2);
        assert_eq!(state.selected_commit_id(), Some("C2"));
        assert!(state.end_of_history());
    }

    #[test]
    fn incompatible_cursor_restarts_from_newest_page_and_informs_user() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200)],
            Some("cursor-1"),
        );
        state.apply_response(first_response(&request, payload));
        assert!(state.select_commit("C2"));

        let more_request = state.request_next_page().unwrap();
        let old_generation = more_request.generation;
        let restart_request = state
            .apply_response(more_failure(
                &more_request,
                ErrorKind::IncompatibleCursor,
                "incompatible history cursor: HEAD changed",
            ))
            .unwrap();
        assert!(restart_request.generation > old_generation);
        assert_eq!(state.loading(), LoadingState::Initial);
        assert!(state.pages().is_empty());
        assert!(state.selected_commit_id().is_none());

        let stale = more_response(&more_request, vec![commit("C1", &[], 100)], None);
        assert!(state.apply_response(stale).is_none());

        state.apply_response(first_response(
            &restart_request,
            first_payload(
                repository_info("repo", Some("N1")),
                vec![commit("N1", &[], 400)],
                None,
            ),
        ));
        assert_eq!(
            state.repository().unwrap().head,
            Head::Branch {
                name: "main".to_owned(),
                commit: "N1".to_owned(),
            }
        );
        assert_eq!(state.selected_commit_id(), Some("N1"));
        assert_eq!(state.commit_count(), 1);
        assert!(
            state
                .notice()
                .is_some_and(|notice| notice.contains("history changed"))
        );
    }

    #[test]
    fn startup_outside_repository_shows_welcome_state_without_error() {
        let mut state = HistoryState::new();
        let request = state.start_open("outside").unwrap();
        state.apply_response(first_failure_kind(
            &request,
            ErrorKind::NotARepository,
            "not a Git repository",
        ));
        assert!(state.repository().is_none());
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.error().is_none());
        assert!(state.notice().is_none());
        assert!(state.selected_commit_id().is_none());
        assert_eq!(state.commit_count(), 0);
        assert!(state.refresh().is_none());
        assert!(state.retry().is_none());
        assert!(state.restart_history().is_none());
    }

    #[test]
    fn refresh_uses_the_original_repository_path_and_keeps_identity() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo-origin").unwrap();
        let payload = first_payload(
            repository_info("repo-origin", Some("C2")),
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        state.apply_response(first_response(&request, payload));
        assert_eq!(state.repository().unwrap().input_path, "repo-origin");

        let refresh = state.refresh().unwrap();
        match &refresh.kind {
            WorkerRequestKind::First { path } => assert_eq!(path, "repo-origin"),
            other => panic!("unexpected refresh request: {other:?}"),
        }

        let failed =
            first_failure_kind(&refresh, ErrorKind::NotARepository, "not a Git repository");
        state.apply_response(failed);
        assert!(state.error().is_some());
        assert_eq!(state.repository().unwrap().input_path, "repo-origin");
    }

    #[test]
    fn refresh_preserves_available_selection_and_falls_back_to_newest() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C3")),
            vec![
                commit("C3", &["C2"], 300),
                commit("C2", &["C1"], 200),
                commit("C1", &[], 100),
            ],
            None,
        );
        state.apply_response(first_response(&request, payload));
        assert!(state.select_commit("C2"));

        let refresh = state.refresh().unwrap();
        match &refresh.kind {
            WorkerRequestKind::First { path } => assert_eq!(path, "repo"),
            other => panic!("unexpected refresh request: {other:?}"),
        }
        assert!(state.pages().is_empty());
        assert_eq!(state.loading(), LoadingState::Initial);
        state.apply_response(first_response(
            &refresh,
            first_payload(
                repository_info("repo", Some("N1")),
                vec![commit("N1", &["C3"], 400), commit("C3", &[], 300)],
                None,
            ),
        ));
        assert_eq!(state.selected_commit_id(), Some("N1"));
        assert!(
            state
                .notice()
                .is_some_and(|notice| notice.contains("HEAD changed"))
        );

        let refresh_again = state.refresh().unwrap();
        state.apply_response(first_response(
            &refresh_again,
            first_payload(
                repository_info("repo", Some("N1")),
                vec![commit("N1", &["C3"], 400), commit("C3", &[], 300)],
                None,
            ),
        ));
        assert_eq!(state.selected_commit_id(), Some("N1"));
    }

    #[test]
    fn large_history_requests_only_requested_pages() {
        const TOTAL: usize = 2000;
        let mut state = HistoryState::new();
        let first_request = state.start_open("large").unwrap();
        let first_commits: Vec<Commit> = (0..INITIAL_PAGE_SIZE)
            .map(|index| {
                let parent = format!("c{}", index + 1);
                commit(
                    &format!("c{index}"),
                    &[parent.as_str()],
                    10_000 - index as i64,
                )
            })
            .collect();
        let first_payload = FirstPagePayload {
            repository: repository_info("large", Some("c0")),
            page: PagePayload {
                graph_page: GraphState::new().layout_page(first_commits),
                next_cursor: Some(HistoryCursor::test_token("cursor-1")),
                has_more: true,
            },
        };
        state.apply_response(first_response(&first_request, first_payload));
        assert_eq!(state.commit_count(), INITIAL_PAGE_SIZE);
        assert_eq!(state.pages().len(), 1);
        assert_eq!(state.selected_commit_id(), Some("c0"));

        let mut expected_rows = INITIAL_PAGE_SIZE;
        for page in 1..(TOTAL / NEXT_PAGE_SIZE) {
            let request = state.request_next_page().unwrap();
            assert_eq!(state.loading(), LoadingState::More);
            let start = page * NEXT_PAGE_SIZE;
            let end = start + NEXT_PAGE_SIZE;
            let commits: Vec<Commit> = (start..end)
                .map(|index| {
                    if index + 1 < TOTAL {
                        let parent = format!("c{}", index + 1);
                        commit(
                            &format!("c{index}"),
                            &[parent.as_str()],
                            10_000 - index as i64,
                        )
                    } else {
                        commit(&format!("c{index}"), &[], 10_000 - index as i64)
                    }
                })
                .collect();
            let has_more = end < TOTAL;
            let cursor = has_more.then(|| format!("cursor-{}", page + 1));
            let response = if has_more {
                more_response(&request, commits, Some(cursor.as_deref().unwrap()))
            } else {
                more_response(&request, commits, None)
            };
            state.apply_response(response);
            expected_rows += NEXT_PAGE_SIZE;
            assert_eq!(state.commit_count(), expected_rows);
            assert_eq!(state.pages().len(), page + 1);
            assert_eq!(state.selected_commit_id(), Some("c0"));
            assert_eq!(state.end_of_history(), !has_more);
        }

        assert_eq!(state.commit_count(), TOTAL);
        assert_eq!(state.pages().len(), TOTAL / NEXT_PAGE_SIZE);
        assert!(state.end_of_history());
        assert!(state.request_next_page().is_none());
        assert_eq!(state.selected_commit_id(), Some("c0"));
        assert!(
            state
                .pages()
                .iter()
                .all(|page| page.continuation.active_connections().is_empty())
        );
        assert!(state.graph_state().active_connections().is_empty());
    }

    #[test]
    fn empty_path_is_rejected_without_starting_a_request() {
        let mut state = HistoryState::new();
        assert!(state.start_open("   ").is_none());
        let error = state.error().unwrap();
        assert_eq!(error.message, "enter a repository path");
        assert_eq!(error.recovery, ErrorRecovery::None);
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.repository().is_none());
    }

    fn changed_file(path: &str) -> ChangedFile {
        ChangedFile {
            path: path.as_bytes().to_vec(),
            change_kind: FileChangeKind::Modified,
            old_mode: Some(0o100644),
            new_mode: Some(0o100644),
            old_oid: Some("old".to_owned()),
            new_oid: Some("new".to_owned()),
            old_size: Some(1),
            new_size: Some(2),
        }
    }

    fn changes_payload(
        commit_id: &str,
        parent_index: Option<usize>,
        files: Vec<ChangedFile>,
    ) -> CommitChanges {
        let comparison = match parent_index {
            Some(index) => DiffComparison::Parent {
                index,
                parent_id: format!("parent-{index}"),
            },
            None => DiffComparison::RootAgainstEmptyTree,
        };
        CommitChanges {
            commit_id: commit_id.to_owned(),
            comparison,
            total_files: files.len(),
            files,
            truncated: false,
        }
    }

    fn diff_payload(commit_id: &str, parent_index: Option<usize>, path: &str) -> FileDiff {
        FileDiff {
            commit_id: commit_id.to_owned(),
            parent_index,
            path: path.as_bytes().to_vec(),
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
        }
    }

    fn changes_response(request: &WorkerRequest, changes: CommitChanges) -> WorkerResponse {
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::CommitChanges(Ok(changes)),
        }
    }

    fn diff_response(request: &WorkerRequest, diff: FileDiff) -> WorkerResponse {
        WorkerResponse {
            generation: request.generation,
            request_id: request.request_id,
            outcome: LoadOutcome::FileDiff(Ok(diff)),
        }
    }

    #[test]
    fn inspector_tracks_selection_merge_parent_and_file() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("M")),
            vec![
                commit("M", &["P1", "P2"], 300),
                commit("P1", &[], 200),
                commit("P2", &[], 100),
            ],
            None,
        );
        state.apply_response(first_response(&request, payload));
        assert_eq!(state.selected_commit_id(), Some("M"));
        assert_eq!(state.selected_parent_index(), Some(0));

        let changes_request = state.request_selected_changes().unwrap();
        assert!(state.is_changes_loading());
        match &changes_request.kind {
            WorkerRequestKind::CommitChanges {
                commit_id,
                parent_index,
                ..
            } => {
                assert_eq!(commit_id, "M");
                assert_eq!(*parent_index, Some(0));
            }
            other => panic!("unexpected request: {other:?}"),
        }
        assert!(state.request_selected_changes().is_none());

        state.apply_response(changes_response(
            &changes_request,
            changes_payload("M", Some(0), vec![changed_file("a.txt")]),
        ));
        assert!(!state.is_changes_loading());
        assert_eq!(state.changes().unwrap().files.len(), 1);
        assert_eq!(
            state.changes().unwrap().comparison,
            DiffComparison::Parent {
                index: 0,
                parent_id: "parent-0".to_owned(),
            }
        );

        assert!(state.select_file(b"a.txt"));
        assert!(state.select_file(b"a.txt"));
        assert!(!state.select_file(b"missing.txt"));
        let diff_request = state.request_selected_file_diff().unwrap();
        assert!(state.is_diff_loading());
        match &diff_request.kind {
            WorkerRequestKind::FileDiff {
                commit_id,
                parent_index,
                file_path,
                ..
            } => {
                assert_eq!(commit_id, "M");
                assert_eq!(*parent_index, Some(0));
                assert_eq!(file_path, b"a.txt");
            }
            other => panic!("unexpected request: {other:?}"),
        }
        state.apply_response(diff_response(
            &diff_request,
            diff_payload("M", Some(0), "a.txt"),
        ));
        assert_eq!(state.diff().unwrap().path, b"a.txt");

        assert!(state.select_parent(1));
        assert!(!state.select_parent(2));
        assert_eq!(state.selected_parent_index(), Some(1));
        assert!(state.changes().is_none());
        assert!(state.diff().is_none());
        assert!(state.selected_file_path().is_none());
        let changes_request = state.request_selected_changes().unwrap();
        match &changes_request.kind {
            WorkerRequestKind::CommitChanges { parent_index, .. } => {
                assert_eq!(*parent_index, Some(1));
            }
            other => panic!("unexpected request: {other:?}"),
        }

        assert!(state.select_commit("P1"));
        assert_eq!(state.selected_parent_index(), None);
        assert!(state.changes().is_none());
        assert!(state.diff().is_none());
        let changes_request = state.request_selected_changes().unwrap();
        match &changes_request.kind {
            WorkerRequestKind::CommitChanges { parent_index, .. } => {
                assert_eq!(*parent_index, None);
            }
            other => panic!("unexpected request: {other:?}"),
        }
    }

    #[test]
    fn stale_inspector_responses_are_ignored() {
        let mut state = HistoryState::new();
        let first_request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        state.apply_response(first_response(&first_request, payload));

        let old_changes_request = state.request_selected_changes().unwrap();
        assert!(state.select_commit("C1"));
        assert!(state.changes().is_none());
        assert!(!state.is_changes_loading());
        state.apply_response(changes_response(
            &old_changes_request,
            changes_payload("C2", None, vec![changed_file("old.txt")]),
        ));
        assert!(state.changes().is_none());

        let changes_request = state.request_selected_changes().unwrap();
        state.apply_response(changes_response(
            &changes_request,
            changes_payload("C1", None, vec![changed_file("new.txt")]),
        ));
        assert_eq!(state.changes().unwrap().commit_id, "C1");

        assert!(state.select_file(b"new.txt"));
        let old_diff_request = state.request_selected_file_diff().unwrap();
        state.apply_response(diff_response(
            &old_diff_request,
            diff_payload("C1", None, "new.txt"),
        ));
        assert_eq!(state.diff().unwrap().path, b"new.txt");

        assert!(state.select_commit("C2"));
        assert!(state.diff().is_none());
        state.apply_response(diff_response(
            &old_diff_request,
            diff_payload("C1", None, "new.txt"),
        ));
        assert!(state.diff().is_none());

        let generation = state.generation();
        let changes_request = state.request_selected_changes().unwrap();
        let old_generation_response = WorkerResponse {
            generation: generation - 1,
            request_id: changes_request.request_id,
            outcome: LoadOutcome::CommitChanges(Ok(changes_payload("C2", None, Vec::new()))),
        };
        state.apply_response(old_generation_response);
        assert!(state.changes().is_none());
        assert!(state.is_changes_loading());
    }

    #[test]
    fn inspector_errors_retry_and_release_old_data() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200), commit("C1", &[], 100)],
            None,
        );
        state.apply_response(first_response(&request, payload));

        let failed_changes = state.request_selected_changes().unwrap();
        state.apply_response(WorkerResponse {
            generation: failed_changes.generation,
            request_id: failed_changes.request_id,
            outcome: LoadOutcome::CommitChanges(Err(LoadFailure {
                kind: ErrorKind::Failed,
                message: "changes failed".to_owned(),
            })),
        });
        assert!(state.changes().is_none());
        let error = state.changes_error().unwrap();
        assert_eq!(error.recovery, ErrorRecovery::Retry);
        assert!(state.request_selected_changes().is_none());

        let retry_changes = state.retry_changes().unwrap();
        assert!(state.changes_error().is_none());
        assert!(state.is_changes_loading());
        state.apply_response(changes_response(
            &retry_changes,
            changes_payload(
                "C2",
                None,
                vec![changed_file("a.txt"), changed_file("b.txt")],
            ),
        ));
        assert_eq!(state.changes().unwrap().files.len(), 2);

        assert!(state.select_file(b"a.txt"));
        let failed_diff = state.request_selected_file_diff().unwrap();
        state.apply_response(WorkerResponse {
            generation: failed_diff.generation,
            request_id: failed_diff.request_id,
            outcome: LoadOutcome::FileDiff(Err(LoadFailure {
                kind: ErrorKind::Failed,
                message: "diff failed".to_owned(),
            })),
        });
        assert!(state.diff().is_none());
        assert_eq!(state.diff_error().unwrap().recovery, ErrorRecovery::Retry);
        assert!(state.request_selected_file_diff().is_none());

        let retry_diff = state.retry_diff().unwrap();
        assert!(state.diff_error().is_none());
        assert!(state.is_diff_loading());
        state.apply_response(diff_response(
            &retry_diff,
            diff_payload("C2", None, "a.txt"),
        ));
        assert_eq!(state.diff().unwrap().path, b"a.txt");

        assert!(state.select_file(b"b.txt"));
        assert!(state.diff().is_none());
        assert!(state.diff_error().is_none());
        let diff_request = state.request_selected_file_diff().unwrap();
        state.apply_response(diff_response(
            &diff_request,
            diff_payload("C2", None, "b.txt"),
        ));
        assert_eq!(state.diff().unwrap().path, b"b.txt");

        assert!(state.select_commit("C1"));
        assert!(state.changes().is_none());
        assert!(state.diff().is_none());
        assert!(state.selected_file_path().is_none());
    }

    #[test]
    fn history_pagination_and_inspector_requests_remain_independent() {
        let mut state = HistoryState::new();
        let request = state.start_open("repo").unwrap();
        let payload = first_payload(
            repository_info("repo", Some("C2")),
            vec![commit("C2", &["C1"], 200)],
            Some("cursor-1"),
        );
        state.apply_response(first_response(&request, payload));

        let more_request = state.request_next_page().unwrap();
        assert_eq!(state.loading(), LoadingState::More);
        let changes_request = state.request_selected_changes().unwrap();
        assert!(state.is_changes_loading());
        assert_eq!(state.loading(), LoadingState::More);
        assert_ne!(more_request.request_id, changes_request.request_id);
        assert_eq!(state.cursor().is_some(), true);

        state.apply_response(more_response(
            &more_request,
            vec![commit("C1", &[], 100)],
            None,
        ));
        assert_eq!(state.commit_count(), 2);
        assert_eq!(state.loading(), LoadingState::Idle);
        assert!(state.end_of_history());
        assert!(state.is_changes_loading());

        state.apply_response(changes_response(
            &changes_request,
            changes_payload("C2", None, vec![changed_file("a.txt")]),
        ));
        assert_eq!(state.changes().unwrap().commit_id, "C2");
        assert_eq!(state.selected_commit_id(), Some("C2"));
        assert_eq!(state.commit_count(), 2);
    }
}
