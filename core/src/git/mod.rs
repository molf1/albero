// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod diff;
mod graph;
mod history;
mod model;
mod repository;

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

#[cfg(test)]
pub(crate) use diff::build_text_diff_cancellable;
pub use diff::{
    ChangedFile, CommitChanges, DiffComparison, DiffContent, DiffLimit, DiffLine, DiffLineKind,
    FileChangeKind, FileDiff, TextDiff,
};
pub use graph::{GraphEdgeKind, GraphNodeKind, GraphPosition};
pub use history::{CompactCommit, FullHistory};
pub use model::{Branch, BranchKind, Commit, Head, RepositoryOverview};
pub use repository::Repository;

#[derive(Debug)]
pub enum GitError {
    PathNotFound(PathBuf),
    NotARepository(PathBuf),
    UnsupportedObjectFormat(String),
    InvalidArgument(&'static str),
    Canceled,
    Read {
        context: &'static str,
        source: Box<dyn Error + Send + Sync>,
    },
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PathNotFound(path) => {
                write!(f, "repository path does not exist: {}", path.display())
            }
            Self::NotARepository(path) => {
                write!(f, "not a Git repository: {}", path.display())
            }
            Self::UnsupportedObjectFormat(format) => write!(
                f,
                "unsupported Git object format '{format}'; only SHA-1 repositories are supported"
            ),
            Self::InvalidArgument(reason) => write!(f, "invalid request: {reason}"),
            Self::Canceled => write!(f, "operation canceled"),
            Self::Read { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl Error for GitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}
