mod model;
mod repository;

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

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
