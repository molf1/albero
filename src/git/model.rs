use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryOverview {
    pub worktree: Option<PathBuf>,
    pub git_dir: PathBuf,
    pub is_bare: bool,
    pub head: Head,
    pub branches: Vec<Branch>,
    pub latest_commit: Option<Commit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    Branch { name: String, commit: String },
    Detached { commit: String },
    Unborn { branch: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BranchKind {
    Local,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub kind: BranchKind,
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub author_name: String,
    pub author_email: String,
    /// Author timestamp in seconds since the Unix epoch.
    pub author_timestamp: i64,
    /// Committer name.
    pub committer_name: String,
    /// Committer email.
    pub committer_email: String,
    /// Committer timestamp in seconds since the Unix epoch.
    pub timestamp: i64,
    pub message: String,
    pub parent_ids: Vec<String>,
}

/// A bounded initial slice of history in newest-first committer-time order.
///
/// `has_more` is true when at least one reachable commit was left out.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitBatch {
    pub commits: Vec<Commit>,
    pub has_more: bool,
}

/// Opaque continuation token for [`crate::git::Repository::history_page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryCursor(String);

impl HistoryCursor {
    pub(super) fn new(token: String) -> Self {
        Self(token)
    }

    pub(super) fn token(&self) -> &str {
        &self.0
    }

    #[cfg(test)]
    pub(crate) fn test_token(token: impl Into<String>) -> Self {
        Self(token.into())
    }
}

/// A bounded page of commits in newest-first committer-time order.
///
/// Commits with equal committer timestamps are ordered deterministically by commit id
/// among the currently queued commits. `next_cursor` is present exactly when `has_more`
/// is true. A cursor is valid only for the repository and HEAD snapshot it was created
/// for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitPage {
    pub commits: Vec<Commit>,
    pub next_cursor: Option<HistoryCursor>,
    pub has_more: bool,
}
