mod diff;
#[allow(dead_code)]
mod graph;
mod model;
mod repository;

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

#[cfg(test)]
pub(crate) use diff::build_text_diff_cancellable;
#[allow(unused_imports)]
pub use diff::{
    ChangedFile, CommitChanges, DIFF_CONTEXT_LINES, DiffComparison, DiffContent, DiffHunk,
    DiffLimit, DiffLine, DiffLineKind, FileChangeKind, FileDiff, MAX_CHANGED_FILES,
    MAX_DIFF_BLOB_BYTES, MAX_DIFF_EDIT_DISTANCE, MAX_DIFF_LINES, MAX_DIFF_OUTPUT_BYTES,
    MAX_DIFF_OUTPUT_LINES, TextDiff,
};
#[allow(unused_imports)]
pub use graph::{
    GraphConnection, GraphEdge, GraphEdgeKind, GraphNode, GraphNodeKind, GraphPage, GraphPosition,
    GraphRow, GraphState,
};
pub use model::{
    Branch, BranchKind, Commit, CommitBatch, CommitPage, Head, HistoryCursor, RepositoryOverview,
};
pub use repository::Repository;

#[derive(Debug)]
pub enum GitError {
    PathNotFound(PathBuf),
    NotARepository(PathBuf),
    UnsupportedObjectFormat(String),
    InvalidCursor(&'static str),
    IncompatibleCursor(&'static str),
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
            Self::InvalidCursor(reason) => write!(f, "invalid history cursor: {reason}"),
            Self::IncompatibleCursor(reason) => {
                write!(f, "incompatible history cursor: {reason}")
            }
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
