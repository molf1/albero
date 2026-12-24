// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryOverview {
    pub worktree: Option<PathBuf>,
    pub git_dir: PathBuf,
    pub is_bare: bool,
    pub head: Head,
    pub branches: Vec<Branch>,
    pub tags: Vec<(String, String)>,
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
