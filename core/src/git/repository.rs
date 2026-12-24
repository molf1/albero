// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::path::{Path, PathBuf};

use gix::ObjectId;
use gix::objs::TreeRefIter;
use gix::objs::tree::EntryMode;

use super::diff::{
    ChangedFile, CommitChanges, DiffComparison, DiffContent, DiffLimit, FileChangeKind, FileDiff,
    MAX_CHANGED_FILES, MAX_DIFF_BLOB_BYTES, build_text_diff_cancellable,
};
use super::{Branch, BranchKind, Commit, GitError, Head, RepositoryOverview};

pub struct Repository {
    pub(super) inner: gix::Repository,
}

impl Repository {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, GitError> {
        let path = path.as_ref();
        let metadata = match std::fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(GitError::PathNotFound(path.to_path_buf()));
            }
            Err(err) => {
                return Err(GitError::Read {
                    context: "could not inspect repository path",
                    source: Box::new(err),
                });
            }
        };
        if !metadata.is_dir() {
            return Err(GitError::NotARepository(path.to_path_buf()));
        }

        let absolute = std::path::absolute(path).map_err(|err| GitError::Read {
            context: "could not resolve repository path",
            source: Box::new(err),
        })?;
        let inner = gix::open(absolute.clone()).map_err(|err| map_open_error(err, absolute))?;
        Ok(Self { inner })
    }

    pub fn overview(&self) -> Result<RepositoryOverview, GitError> {
        let mut head = self
            .inner
            .head()
            .map_err(|err| read_error("failed to read HEAD", err))?;
        let branch_name = head.referent_name().map(short_ref_name);
        let detached = head.is_detached();
        let unborn = head.is_unborn();
        let head_commit = if unborn {
            None
        } else {
            Some(
                head.peel_to_commit()
                    .map_err(|err| read_error("failed to resolve HEAD commit", err))?,
            )
        };

        let (head, latest_commit) = match head_commit {
            None => (
                Head::Unborn {
                    branch: branch_name.unwrap_or_else(|| "HEAD".to_owned()),
                },
                None,
            ),
            Some(commit) => {
                let id = commit.id().to_string();
                let head = if detached {
                    Head::Detached { commit: id }
                } else {
                    Head::Branch {
                        name: branch_name.unwrap_or_else(|| "HEAD".to_owned()),
                        commit: id,
                    }
                };
                (head, Some(commit_to_model(&commit)?))
            }
        };

        Ok(RepositoryOverview {
            worktree: self.inner.workdir().map(Path::to_path_buf),
            git_dir: self.inner.git_dir().to_path_buf(),
            is_bare: self.inner.is_bare(),
            head,
            branches: self.branches()?,
            tags: self.tags()?,
            latest_commit,
        })
    }

    pub fn commit_subject(&self, commit_id: &str) -> Result<String, GitError> {
        let commit_oid = parse_commit_id(commit_id)?;
        let commit = self
            .inner
            .find_commit(commit_oid)
            .map_err(|err| read_error("failed to read commit", err))?;
        let message = commit
            .message_raw()
            .map_err(|err| read_error("failed to read commit message", err))?;
        let first = message.split(|&b| b == b'\n').next().unwrap_or(&[]);
        Ok(String::from_utf8_lossy(first)
            .trim_end_matches('\r')
            .trim()
            .to_owned())
    }

    pub fn commit_details(&self, commit_id: &str) -> Result<Commit, GitError> {
        let commit_oid = parse_commit_id(commit_id)?;
        let commit = self
            .inner
            .find_commit(commit_oid)
            .map_err(|err| read_error("failed to read commit", err))?;
        commit_to_model(&commit)
    }

    pub fn commit_changes(
        &self,
        commit_id: &str,
        parent_index: Option<usize>,
    ) -> Result<CommitChanges, GitError> {
        let commit_oid = parse_commit_id(commit_id)?;
        let commit = self
            .inner
            .find_commit(commit_oid)
            .map_err(|err| read_error("failed to read commit", err))?;
        let new_tree_id = commit
            .tree_id()
            .map_err(|err| read_error("failed to read commit tree", err))?
            .detach();
        let parent_ids: Vec<ObjectId> = commit.parent_ids().map(|id| id.detach()).collect();
        let (old_tree_id, comparison) = if parent_ids.is_empty() {
            if parent_index.is_some() {
                return Err(GitError::InvalidArgument(
                    "root commit has no parent to compare against",
                ));
            }
            (None, DiffComparison::RootAgainstEmptyTree)
        } else {
            let index = parent_index.unwrap_or(0);
            let Some(&parent_id) = parent_ids.get(index) else {
                return Err(GitError::InvalidArgument("parent index out of range"));
            };
            let parent = self
                .inner
                .find_commit(parent_id)
                .map_err(|err| read_error("failed to read parent commit", err))?;
            let old_tree_id = parent
                .tree_id()
                .map_err(|err| read_error("failed to read parent tree", err))?
                .detach();
            (
                Some(old_tree_id),
                DiffComparison::Parent {
                    index,
                    parent_id: parent_id.to_string(),
                },
            )
        };

        let raw_changes = self.collect_tree_changes(old_tree_id, new_tree_id)?;
        let total_files = raw_changes.len();
        let truncated = total_files > MAX_CHANGED_FILES;
        let mut files = Vec::with_capacity(total_files.min(MAX_CHANGED_FILES));
        for raw in raw_changes.into_iter().take(MAX_CHANGED_FILES) {
            files.push(self.changed_file_from_raw(raw)?);
        }
        Ok(CommitChanges {
            commit_id: commit.id().to_string(),
            comparison,
            files,
            total_files,
            truncated,
        })
    }

    pub(crate) fn file_diff_cancellable(
        &self,
        commit_id: &str,
        parent_index: Option<usize>,
        path: &[u8],
        cancel: &dyn Fn() -> bool,
    ) -> Result<FileDiff, GitError> {
        ensure_not_canceled(cancel)?;
        let commit_oid = parse_commit_id(commit_id)?;
        let commit = self
            .inner
            .find_commit(commit_oid)
            .map_err(|err| read_error("failed to read commit", err))?;
        let new_tree_id = commit
            .tree_id()
            .map_err(|err| read_error("failed to read commit tree", err))?
            .detach();
        let parent_ids: Vec<ObjectId> = commit.parent_ids().map(|id| id.detach()).collect();
        let (old_tree_id, resolved_parent_index) = if parent_ids.is_empty() {
            if parent_index.is_some() {
                return Err(GitError::InvalidArgument(
                    "root commit has no parent to compare against",
                ));
            }
            (None, None)
        } else {
            let index = parent_index.unwrap_or(0);
            let Some(&parent_id) = parent_ids.get(index) else {
                return Err(GitError::InvalidArgument("parent index out of range"));
            };
            let parent = self
                .inner
                .find_commit(parent_id)
                .map_err(|err| read_error("failed to read parent commit", err))?;
            let old_tree_id = parent
                .tree_id()
                .map_err(|err| read_error("failed to read parent tree", err))?
                .detach();
            (Some(old_tree_id), Some(index))
        };

        ensure_not_canceled(cancel)?;
        let raw_changes = self.collect_tree_changes(old_tree_id, new_tree_id)?;
        ensure_not_canceled(cancel)?;
        let Some(raw) = raw_changes.into_iter().find(|change| change.path == path) else {
            return Err(GitError::InvalidArgument(
                "file is not changed in this commit comparison",
            ));
        };

        let old_mode = raw.old_mode;
        let new_mode = raw.new_mode;
        let old_oid = raw.old_oid;
        let new_oid = raw.new_oid;
        let change_kind = classify_change(old_mode, new_mode, old_oid, new_oid);
        let old_size = self.blob_size(old_mode, old_oid)?;
        let new_size = self.blob_size(new_mode, new_oid)?;

        let content = if old_mode.is_some_and(|mode| mode.is_commit())
            || new_mode.is_some_and(|mode| mode.is_commit())
        {
            DiffContent::Submodule
        } else if old_size.is_some_and(|size| size > MAX_DIFF_BLOB_BYTES as u64)
            || new_size.is_some_and(|size| size > MAX_DIFF_BLOB_BYTES as u64)
        {
            DiffContent::Oversized(DiffLimit::BlobBytes {
                limit: MAX_DIFF_BLOB_BYTES,
            })
        } else {
            ensure_not_canceled(cancel)?;
            let old_bytes = match old_oid {
                Some(oid) => self.load_blob_bytes(oid)?,
                None => Vec::new(),
            };
            ensure_not_canceled(cancel)?;
            let new_bytes = match new_oid {
                Some(oid) => self.load_blob_bytes(oid)?,
                None => Vec::new(),
            };
            ensure_not_canceled(cancel)?;
            match build_text_diff_cancellable(&old_bytes, &new_bytes, cancel) {
                Ok(text) => DiffContent::Text(text),
                Err(super::diff::TextDiffError::Binary) => DiffContent::Binary,
                Err(super::diff::TextDiffError::UnsupportedText) => DiffContent::UnsupportedText,
                Err(super::diff::TextDiffError::Oversized(limit)) => DiffContent::Oversized(limit),
                Err(super::diff::TextDiffError::Canceled) => return Err(GitError::Canceled),
            }
        };
        ensure_not_canceled(cancel)?;

        Ok(FileDiff {
            commit_id: commit.id().to_string(),
            parent_index: resolved_parent_index,
            path: raw.path,
            change_kind,
            old_mode: old_mode.map(mode_value),
            new_mode: new_mode.map(mode_value),
            old_oid: old_oid.map(|oid| oid.to_string()),
            new_oid: new_oid.map(|oid| oid.to_string()),
            old_size,
            new_size,
            content,
        })
    }

    fn collect_tree_changes(
        &self,
        old_tree_id: Option<ObjectId>,
        new_tree_id: ObjectId,
    ) -> Result<Vec<RawTreeChange>, GitError> {
        let old_tree = match old_tree_id {
            Some(tree_id) => self
                .inner
                .find_tree(tree_id)
                .map_err(|err| read_error("failed to read parent tree", err))?,
            None => self.inner.empty_tree(),
        };
        let new_tree = self
            .inner
            .find_tree(new_tree_id)
            .map_err(|err| read_error("failed to read commit tree", err))?;
        let old_entries = TreeRefIter::from_bytes(&old_tree.data, old_tree.id.kind());
        let new_entries = TreeRefIter::from_bytes(&new_tree.data, new_tree.id.kind());
        let mut state = gix::diff::tree::State::default();
        let mut recorder = gix::diff::tree::Recorder::default();
        gix::diff::tree(
            old_entries,
            new_entries,
            &mut state,
            &self.inner,
            &mut recorder,
        )
        .map_err(|err| GitError::Read {
            context: "failed to compare commit trees",
            source: Box::new(err),
        })?;

        let mut changes = Vec::new();
        for change in recorder.records {
            use gix::diff::tree::recorder::Change as Recorded;
            match change {
                Recorded::Addition {
                    entry_mode,
                    oid,
                    path,
                    ..
                } if !entry_mode.is_tree() => {
                    let path_bytes: &[u8] = path.as_ref();
                    changes.push(RawTreeChange {
                        path: path_bytes.to_vec(),
                        old_mode: None,
                        new_mode: Some(entry_mode),
                        old_oid: None,
                        new_oid: Some(oid),
                    });
                }
                Recorded::Deletion {
                    entry_mode,
                    oid,
                    path,
                    ..
                } if !entry_mode.is_tree() => {
                    let path_bytes: &[u8] = path.as_ref();
                    changes.push(RawTreeChange {
                        path: path_bytes.to_vec(),
                        old_mode: Some(entry_mode),
                        new_mode: None,
                        old_oid: Some(oid),
                        new_oid: None,
                    });
                }
                Recorded::Modification {
                    previous_entry_mode,
                    previous_oid,
                    entry_mode,
                    oid,
                    path,
                } if !previous_entry_mode.is_tree() && !entry_mode.is_tree() => {
                    let path_bytes: &[u8] = path.as_ref();
                    changes.push(RawTreeChange {
                        path: path_bytes.to_vec(),
                        old_mode: Some(previous_entry_mode),
                        new_mode: Some(entry_mode),
                        old_oid: Some(previous_oid),
                        new_oid: Some(oid),
                    });
                }
                _ => {}
            }
        }
        changes.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(changes)
    }

    fn changed_file_from_raw(&self, raw: RawTreeChange) -> Result<ChangedFile, GitError> {
        let old_size = self.blob_size(raw.old_mode, raw.old_oid)?;
        let new_size = self.blob_size(raw.new_mode, raw.new_oid)?;
        Ok(ChangedFile {
            change_kind: classify_change(raw.old_mode, raw.new_mode, raw.old_oid, raw.new_oid),
            path: raw.path,
            old_mode: raw.old_mode.map(mode_value),
            new_mode: raw.new_mode.map(mode_value),
            old_oid: raw.old_oid.map(|oid| oid.to_string()),
            new_oid: raw.new_oid.map(|oid| oid.to_string()),
            old_size,
            new_size,
        })
    }

    fn blob_size(
        &self,
        mode: Option<EntryMode>,
        oid: Option<ObjectId>,
    ) -> Result<Option<u64>, GitError> {
        match (mode, oid) {
            (Some(mode), Some(oid)) if mode.is_blob_or_symlink() => {
                let header = self
                    .inner
                    .find_header(oid)
                    .map_err(|err| read_error("failed to read blob header", err))?;
                Ok(Some(header.size()))
            }
            _ => Ok(None),
        }
    }

    fn load_blob_bytes(&self, oid: ObjectId) -> Result<Vec<u8>, GitError> {
        let mut blob = self
            .inner
            .find_blob(oid)
            .map_err(|err| read_error("failed to read blob", err))?;
        Ok(std::mem::take(&mut blob.data))
    }

    fn tags(&self) -> Result<Vec<(String, String)>, GitError> {
        let references = self
            .inner
            .references()
            .map_err(|err| read_error("failed to list references", err))?;
        let mut tags = Vec::new();
        for item in references
            .tags()
            .map_err(|err| read_error("failed to list tags", err))?
        {
            let mut reference = item.map_err(|err| read_error("failed to read tag", err))?;
            let name = short_ref_name(reference.name());
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve tag commit", err))?;
            tags.push((name, commit.id().to_string()));
        }
        tags.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(tags)
    }

    fn branches(&self) -> Result<Vec<Branch>, GitError> {
        let references = self
            .inner
            .references()
            .map_err(|err| read_error("failed to list references", err))?;
        let mut branches = Vec::new();

        for item in references
            .local_branches()
            .map_err(|err| read_error("failed to list local branches", err))?
        {
            let mut reference =
                item.map_err(|err| read_error("failed to read local branch", err))?;
            let name = short_ref_name(reference.name());
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve local branch commit", err))?;
            branches.push(Branch {
                name,
                kind: BranchKind::Local,
                commit: commit.id().to_string(),
            });
        }

        for item in references
            .remote_branches()
            .map_err(|err| read_error("failed to list remote branches", err))?
        {
            let mut reference =
                item.map_err(|err| read_error("failed to read remote branch", err))?;
            if reference.target().try_id().is_none() {
                continue;
            }
            let name = short_ref_name(reference.name());
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve remote branch commit", err))?;
            branches.push(Branch {
                name,
                kind: BranchKind::Remote,
                commit: commit.id().to_string(),
            });
        }

        branches.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
        Ok(branches)
    }
}

struct RawTreeChange {
    path: Vec<u8>,
    old_mode: Option<EntryMode>,
    new_mode: Option<EntryMode>,
    old_oid: Option<ObjectId>,
    new_oid: Option<ObjectId>,
}

fn parse_commit_id(commit_id: &str) -> Result<ObjectId, GitError> {
    ObjectId::from_hex(commit_id.as_bytes())
        .map_err(|_| GitError::InvalidArgument("invalid commit id"))
}

fn ensure_not_canceled(cancel: &dyn Fn() -> bool) -> Result<(), GitError> {
    if cancel() {
        Err(GitError::Canceled)
    } else {
        Ok(())
    }
}

fn mode_value(mode: EntryMode) -> u32 {
    u32::from(mode.normalized().value())
}

fn coarse_mode_kind(mode: EntryMode) -> u8 {
    if mode.is_tree() {
        0
    } else if mode.is_link() {
        1
    } else if mode.is_commit() {
        2
    } else {
        3
    }
}

fn classify_change(
    old_mode: Option<EntryMode>,
    new_mode: Option<EntryMode>,
    old_oid: Option<ObjectId>,
    new_oid: Option<ObjectId>,
) -> FileChangeKind {
    match (old_mode, new_mode) {
        (None, Some(_)) => FileChangeKind::Added,
        (Some(_), None) => FileChangeKind::Deleted,
        (Some(old), Some(new)) if coarse_mode_kind(old) != coarse_mode_kind(new) => {
            FileChangeKind::TypeChanged
        }
        (Some(_), Some(_)) if old_oid != new_oid || old_mode != new_mode => {
            FileChangeKind::Modified
        }
        _ => FileChangeKind::Modified,
    }
}

fn short_ref_name(name: &gix::refs::FullNameRef) -> String {
    name.shorten().to_string()
}

fn commit_to_model(commit: &gix::Commit<'_>) -> Result<Commit, GitError> {
    let author = commit
        .author()
        .map_err(|err| read_error("failed to read commit author", err))?;
    let author_name = author.name.to_string();
    let author_email = author.email.to_string();
    let author_timestamp = author
        .time()
        .map_err(|err| read_error("failed to read commit author time", err))?
        .seconds;
    let committer = commit
        .committer()
        .map_err(|err| read_error("failed to read commit committer", err))?;
    let committer_name = committer.name.to_string();
    let committer_email = committer.email.to_string();
    let timestamp = commit
        .time()
        .map_err(|err| read_error("failed to read commit time", err))?
        .seconds;
    let message = commit
        .message_raw()
        .map_err(|err| read_error("failed to read commit message", err))?
        .to_string();
    let parent_ids = commit.parent_ids().map(|id| id.to_string()).collect();
    Ok(Commit {
        id: commit.id().to_string(),
        author_name,
        author_email,
        author_timestamp,
        committer_name,
        committer_email,
        timestamp,
        message,
        parent_ids,
    })
}

fn map_open_error(err: gix::Error, path: PathBuf) -> GitError {
    if is_unsupported_sha256(&err) {
        return GitError::UnsupportedObjectFormat("sha256".to_owned());
    }
    if err.is_not_found() {
        return GitError::NotARepository(path);
    }
    read_error("failed to open repository", err)
}

fn is_unsupported_sha256(err: &gix::Error) -> bool {
    if !err.is_unsupported() {
        return false;
    }
    let metadata = err.metadata_merged();
    match metadata.get("input") {
        Some(gix::error::MetadataValue::String(value)) => value.eq_ignore_ascii_case("sha256"),
        Some(gix::error::MetadataValue::Bytes(value)) => value.eq_ignore_ascii_case(b"sha256"),
        _ => false,
    }
}

fn read_error(context: &'static str, err: gix::Error) -> GitError {
    GitError::Read {
        context,
        source: Box::new(err),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use gix::bstr::BStr;
    use gix::hash::ObjectId;
    use gix::refs::FullName;
    use gix::refs::transaction::{PreviousValue, RefEdit};

    use super::*;
    use crate::git::{DiffLineKind, FullHistory};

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

    struct MergeIds {
        feature: ObjectId,
        merge: ObjectId,
    }

    fn init_worktree(path: &Path) -> gix::Repository {
        let repo = gix::init(path).unwrap();
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        repo
    }

    fn init_bare(path: &Path) -> gix::Repository {
        let repo = gix::init_bare(path).unwrap();
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        repo
    }

    fn walk_all(repo: &Repository) -> FullHistory {
        repo.walk_all(&AtomicBool::new(false), &mut |_| {}).unwrap()
    }

    fn commit(
        repo: &gix::Repository,
        message: &str,
        author_name: &str,
        author_email: &str,
        timestamp: i64,
        parents: &[ObjectId],
    ) -> ObjectId {
        let time = format!("{timestamp} +0000");
        let author = gix::actor::SignatureRef {
            name: BStr::new(author_name),
            email: BStr::new(author_email),
            time: &time,
        };
        let committer = gix::actor::SignatureRef {
            name: BStr::new("Committer"),
            email: BStr::new("committer@example.com"),
            time: &time,
        };
        repo.new_commit_as(
            committer,
            author,
            message,
            repo.empty_tree().id,
            parents.iter().copied(),
        )
        .unwrap()
        .id
    }

    fn set_ref(repo: &gix::Repository, full_name: &str, target: ObjectId) {
        let full_name: FullName = full_name.try_into().unwrap();
        let edit = RefEdit::update(full_name, target, PreviousValue::Any, "");
        let time = "0 +0000";
        let committer = gix::actor::SignatureRef {
            name: BStr::new("Committer"),
            email: BStr::new("committer@example.com"),
            time,
        };
        repo.edit_references_as(Some(edit), Some(committer))
            .unwrap();
    }

    fn set_branch(repo: &gix::Repository, name: &str, target: ObjectId) {
        set_ref(repo, &format!("refs/heads/{name}"), target);
    }

    fn merge_fixture(path: &Path) -> (gix::Repository, MergeIds) {
        let repo = init_worktree(path);
        let root = commit(&repo, "root", "Alice", "alice@example.com", 100, &[]);
        let main = commit(&repo, "main work", "Bob", "bob@example.com", 150, &[root]);
        let feature = commit(
            &repo,
            "feature work",
            "Carol",
            "carol@example.com",
            250,
            &[root],
        );
        let merge = commit(
            &repo,
            "merge feature",
            "Bob",
            "bob@example.com",
            400,
            &[main, feature],
        );
        set_branch(&repo, "main", merge);
        set_branch(&repo, "feature", feature);
        fs::create_dir_all(repo.git_dir().join("refs/remotes/origin")).unwrap();
        set_ref(&repo, "refs/remotes/origin/main", merge);
        set_ref(&repo, "refs/remotes/origin/feature", feature);
        fs::write(
            repo.git_dir().join("refs/remotes/origin/HEAD"),
            "ref: refs/remotes/origin/main\n",
        )
        .unwrap();
        (repo, MergeIds { feature, merge })
    }

    fn file_diff(
        repo: &Repository,
        commit_id: &str,
        parent_index: Option<usize>,
        path: &[u8],
    ) -> Result<FileDiff, GitError> {
        repo.file_diff_cancellable(commit_id, parent_index, path, &|| false)
    }

    #[test]
    fn rejects_missing_and_non_repository_paths() {
        let dir = TempDir::new("invalid");
        let missing = dir.path.join("missing");
        assert!(matches!(
            Repository::open(&missing),
            Err(GitError::PathNotFound(path)) if path == missing
        ));
        assert!(matches!(
            Repository::open(&dir.path),
            Err(GitError::NotARepository(path)) if path == dir.path
        ));

        let file = dir.path.join("file.txt");
        fs::write(&file, "not a repository").unwrap();
        assert!(matches!(
            Repository::open(&file),
            Err(GitError::NotARepository(path)) if path == file
        ));
    }

    #[test]
    fn rejects_sha256_repository_with_structured_error() {
        let dir = TempDir::new("sha256");
        let git_dir = dir.path.join(".git");
        fs::create_dir_all(git_dir.join("objects")).unwrap();
        fs::create_dir_all(git_dir.join("refs")).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(
            git_dir.join("config"),
            "[core]\n\trepositoryformatversion = 1\n\tbare = false\n[extensions]\n\tobjectformat = sha256\n",
        )
        .unwrap();

        match Repository::open(&dir.path) {
            Err(GitError::UnsupportedObjectFormat(format)) => assert_eq!(format, "sha256"),
            Err(err) => panic!("unexpected error: {err}"),
            Ok(_) => panic!("expected SHA-256 repository to be rejected"),
        }
    }

    #[test]
    fn discovers_local_and_remote_branches_without_remote_head_alias() {
        let dir = TempDir::new("branches");
        let (_git_repo, ids) = merge_fixture(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();
        let overview = repo.overview().unwrap();

        assert_eq!(
            overview.branches,
            vec![
                Branch {
                    name: "feature".to_owned(),
                    kind: BranchKind::Local,
                    commit: ids.feature.to_string(),
                },
                Branch {
                    name: "main".to_owned(),
                    kind: BranchKind::Local,
                    commit: ids.merge.to_string(),
                },
                Branch {
                    name: "origin/feature".to_owned(),
                    kind: BranchKind::Remote,
                    commit: ids.feature.to_string(),
                },
                Branch {
                    name: "origin/main".to_owned(),
                    kind: BranchKind::Remote,
                    commit: ids.merge.to_string(),
                },
            ]
        );
        assert!(
            overview
                .branches
                .iter()
                .all(|branch| branch.name != "origin/HEAD")
        );
    }

    #[test]
    fn opens_git_directory_directly() {
        let dir = TempDir::new("git-dir");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        set_branch(&git_repo, "main", root);
        drop(git_repo);

        let git_dir = dir.path.join(".git");
        let repo = Repository::open(&git_dir).unwrap();
        let overview = repo.overview().unwrap();
        assert_eq!(overview.worktree, Some(dir.path.clone()));
        assert_eq!(overview.git_dir, git_dir);
        assert!(!overview.is_bare);
        assert_eq!(overview.latest_commit.unwrap().id, root.to_string());
    }

    #[test]
    fn commit_changes_and_file_diffs_match_git_cli() {
        use std::process::Command;

        let dir = TempDir::new("diff-cli");
        let git = |args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(&dir.path)
                .args(args)
                .env("GIT_TERMINAL_PROMPT", "0")
                .output()
                .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
            assert!(
                output.status.success(),
                "git {args:?} failed: {}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        let commit_all = |message: &str| {
            git(&["add", "-A"]);
            git(&["commit", "--no-gpg-sign", "-m", message]);
            git(&["rev-parse", "HEAD"]).trim().to_owned()
        };

        git(&["init", "-b", "main"]);
        git(&["config", "user.name", "Diff Tester"]);
        git(&["config", "user.email", "diff@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        git(&["config", "core.autocrlf", "false"]);

        let initial_modify: String = (1..=20).map(|line| format!("line {line}\n")).collect();
        fs::write(dir.path.join("keep.txt"), "unchanged\n").unwrap();
        fs::write(dir.path.join("modify.txt"), &initial_modify).unwrap();
        fs::write(dir.path.join("delete.txt"), "deleted content\n").unwrap();
        fs::write(dir.path.join("no-newline.txt"), "no newline\n").unwrap();
        fs::write(dir.path.join("binary.bin"), [0u8, 1, 2, 3]).unwrap();
        fs::create_dir_all(dir.path.join("dir with space")).unwrap();
        fs::write(dir.path.join("dir with space/caf\u{e9}.txt"), "cafe\n").unwrap();
        let root_id = commit_all("root");

        git(&["checkout", "-b", "feature"]);
        fs::write(dir.path.join("feature.txt"), "feature content\n").unwrap();
        let feature_id = commit_all("feature");

        git(&["checkout", "main"]);
        let new_modify = initial_modify
            .replace("line 2\n", "changed 2\n")
            .replace("line 18\n", "changed 18\n");
        fs::write(dir.path.join("modify.txt"), &new_modify).unwrap();
        fs::remove_file(dir.path.join("delete.txt")).unwrap();
        fs::write(dir.path.join("no-newline.txt"), "no newline").unwrap();
        fs::write(dir.path.join("binary.bin"), [0u8, 1, 2, 4]).unwrap();
        fs::write(
            dir.path.join("dir with space/caf\u{e9}.txt"),
            "changed cafe\n",
        )
        .unwrap();
        fs::write(dir.path.join("empty-add.txt"), "").unwrap();
        let second_id = commit_all("second");
        git(&["merge", "--no-ff", "-m", "merge feature", "feature"]);
        let merge_id = git(&["rev-parse", "HEAD"]).trim().to_owned();

        let repo = Repository::open(&dir.path).unwrap();
        let second_changes = repo.commit_changes(&second_id, None).unwrap();
        assert_eq!(
            second_changes.comparison,
            DiffComparison::Parent {
                index: 0,
                parent_id: root_id.clone(),
            }
        );
        assert_eq!(second_changes.total_files, 6);
        assert!(!second_changes.truncated);
        let names: Vec<String> = second_changes
            .files
            .iter()
            .map(|file| String::from_utf8(file.path.clone()).unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "binary.bin",
                "delete.txt",
                "dir with space/caf\u{e9}.txt",
                "empty-add.txt",
                "modify.txt",
                "no-newline.txt",
            ]
        );
        let modified = second_changes
            .files
            .iter()
            .find(|file| file.path == b"modify.txt")
            .unwrap();
        assert_eq!(modified.change_kind, FileChangeKind::Modified);
        assert_eq!(modified.old_mode, Some(0o100644));
        assert_eq!(modified.new_mode, Some(0o100644));
        assert_eq!(modified.old_size, Some(initial_modify.len() as u64));
        assert_eq!(modified.new_size, Some(new_modify.len() as u64));
        assert!(modified.old_oid.is_some() && modified.new_oid.is_some());

        let empty_added = second_changes
            .files
            .iter()
            .find(|file| file.path == b"empty-add.txt")
            .unwrap();
        assert_eq!(empty_added.change_kind, FileChangeKind::Added);
        assert_eq!(empty_added.old_mode, None);
        assert_eq!(empty_added.new_mode, Some(0o100644));
        assert_eq!(empty_added.new_size, Some(0));

        let deleted = second_changes
            .files
            .iter()
            .find(|file| file.path == b"delete.txt")
            .unwrap();
        assert_eq!(deleted.change_kind, FileChangeKind::Deleted);
        assert_eq!(deleted.old_mode, Some(0o100644));
        assert_eq!(deleted.new_mode, None);
        assert_eq!(deleted.new_size, None);

        let root_changes = repo.commit_changes(&root_id, None).unwrap();
        assert_eq!(
            root_changes.comparison,
            DiffComparison::RootAgainstEmptyTree
        );
        assert_eq!(root_changes.files.len(), 6);
        assert!(
            root_changes
                .files
                .iter()
                .all(|file| file.change_kind == FileChangeKind::Added)
        );
        assert!(repo.commit_changes(&root_id, Some(0)).is_err());
        assert!(repo.commit_changes(&second_id, Some(1)).is_err());

        fn range(start: u32, count: u32) -> String {
            if count == 1 {
                format!("{start}")
            } else {
                format!("{start},{count}")
            }
        }
        fn our_hunk_body(diff: &FileDiff) -> String {
            let DiffContent::Text(text) = &diff.content else {
                return String::new();
            };
            let mut out = String::new();
            for hunk in &text.hunks {
                out.push_str(&format!(
                    "@@ -{} +{} @@\n",
                    range(hunk.old_start, hunk.old_lines),
                    range(hunk.new_start, hunk.new_lines)
                ));
                for line in &hunk.lines {
                    let prefix = match line.kind {
                        DiffLineKind::Context => ' ',
                        DiffLineKind::Addition => '+',
                        DiffLineKind::Deletion => '-',
                    };
                    out.push(prefix);
                    out.push_str(&line.content);
                    out.push('\n');
                    if !line.has_newline {
                        out.push_str("\\ No newline at end of file\n");
                    }
                }
            }
            out
        }
        fn git_hunk_body(patch: &str) -> String {
            let mut out = String::new();
            let mut started = false;
            for line in patch.lines() {
                if let Some(rest) = line.strip_prefix("@@ ") {
                    started = true;
                    let header_end = rest
                        .find(" @@")
                        .map(|index| 3 + index + 3)
                        .unwrap_or(line.len());
                    out.push_str(&line[..header_end]);
                    out.push('\n');
                    continue;
                }
                if started {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            out
        }

        let old_empty_tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
        for path in [
            "modify.txt",
            "delete.txt",
            "no-newline.txt",
            "dir with space/caf\u{e9}.txt",
            "empty-add.txt",
        ] {
            let diff = file_diff(&repo, &second_id, None, path.as_bytes()).unwrap();
            let patch = git(&[
                "diff",
                "--no-ext-diff",
                "--no-color",
                "--no-renames",
                "--unified=3",
                &root_id,
                &second_id,
                "--",
                path,
            ]);
            assert_eq!(our_hunk_body(&diff), git_hunk_body(&patch), "path {path}");
        }

        let modify_diff = file_diff(&repo, &second_id, None, b"modify.txt").unwrap();
        assert_eq!(modify_diff.change_kind, FileChangeKind::Modified);
        assert_eq!(modify_diff.commit_id, second_id);
        assert_eq!(modify_diff.parent_index, Some(0));
        let DiffContent::Text(text) = &modify_diff.content else {
            panic!("expected text diff");
        };
        assert_eq!(text.hunks.len(), 2);
        let no_newline_diff = file_diff(&repo, &second_id, None, b"no-newline.txt").unwrap();
        let DiffContent::Text(text) = &no_newline_diff.content else {
            panic!("expected text diff");
        };
        assert!(text.new_missing_final_newline);
        assert!(!text.old_missing_final_newline);

        let binary_diff = file_diff(&repo, &second_id, None, b"binary.bin").unwrap();
        assert_eq!(binary_diff.content, DiffContent::Binary);
        let binary_patch = git(&[
            "diff",
            "--no-ext-diff",
            "--no-color",
            "--no-renames",
            "--unified=3",
            &root_id,
            &second_id,
            "--",
            "binary.bin",
        ]);
        assert!(binary_patch.contains("Binary files"));

        let empty_diff = file_diff(&repo, &second_id, None, b"empty-add.txt").unwrap();
        let DiffContent::Text(text) = &empty_diff.content else {
            panic!("expected text diff for empty file");
        };
        assert!(text.hunks.is_empty());

        let root_file_diff = file_diff(&repo, &root_id, None, b"modify.txt").unwrap();
        assert_eq!(root_file_diff.parent_index, None);
        let root_patch = git(&[
            "diff",
            "--no-ext-diff",
            "--no-color",
            "--no-renames",
            "--unified=3",
            old_empty_tree,
            &root_id,
            "--",
            "modify.txt",
        ]);
        assert_eq!(our_hunk_body(&root_file_diff), git_hunk_body(&root_patch));
        assert!(file_diff(&repo, &second_id, None, b"keep.txt").is_err());

        let merge_parent_first = repo.commit_changes(&merge_id, Some(0)).unwrap();
        assert_eq!(
            merge_parent_first.comparison,
            DiffComparison::Parent {
                index: 0,
                parent_id: second_id.clone(),
            }
        );
        let merge_first_names: Vec<String> = merge_parent_first
            .files
            .iter()
            .map(|file| String::from_utf8(file.path.clone()).unwrap())
            .collect();
        assert_eq!(merge_first_names, vec!["feature.txt"]);
        assert_eq!(
            merge_parent_first.files[0].change_kind,
            FileChangeKind::Added
        );

        let merge_parent_second = repo.commit_changes(&merge_id, Some(1)).unwrap();
        assert_eq!(
            merge_parent_second.comparison,
            DiffComparison::Parent {
                index: 1,
                parent_id: feature_id.clone(),
            }
        );
        assert!(
            merge_parent_second
                .files
                .iter()
                .all(|file| file.path != b"feature.txt")
        );
        assert!(
            merge_parent_second
                .files
                .iter()
                .any(|file| file.path == b"modify.txt")
        );
        let merge_modify_diff = file_diff(&repo, &merge_id, Some(1), b"modify.txt").unwrap();
        let merge_patch = git(&[
            "diff",
            "--no-ext-diff",
            "--no-color",
            "--no-renames",
            "--unified=3",
            &feature_id,
            &merge_id,
            "--",
            "modify.txt",
        ]);
        assert_eq!(
            our_hunk_body(&merge_modify_diff),
            git_hunk_body(&merge_patch)
        );
        assert!(repo.commit_changes(&merge_id, Some(2)).is_err());
    }

    #[test]
    fn commit_changes_detects_mode_and_type_changes() {
        use std::process::Command;

        let dir = TempDir::new("diff-types");
        let git = |args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(&dir.path)
                .args(args)
                .output()
                .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.name", "Type Tester"]);
        git(&["config", "user.email", "types@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(dir.path.join("mode.txt"), "same content\n").unwrap();
        fs::write(dir.path.join("type.txt"), "target\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "--no-gpg-sign", "-m", "root"]);
        let root_id = git(&["rev-parse", "HEAD"]).trim().to_owned();
        let type_blob = git(&["rev-parse", "HEAD:type.txt"]).trim().to_owned();

        git(&["update-index", "--chmod=+x", "mode.txt"]);
        git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{type_blob},type.txt"),
        ]);
        git(&["commit", "--no-gpg-sign", "-m", "modes"]);
        let second_id = git(&["rev-parse", "HEAD"]).trim().to_owned();

        let repo = Repository::open(&dir.path).unwrap();
        let changes = repo.commit_changes(&second_id, None).unwrap();
        assert_eq!(
            changes.comparison,
            DiffComparison::Parent {
                index: 0,
                parent_id: root_id,
            }
        );
        assert_eq!(changes.files.len(), 2);
        let mode = changes
            .files
            .iter()
            .find(|file| file.path == b"mode.txt")
            .unwrap();
        assert_eq!(mode.change_kind, FileChangeKind::Modified);
        assert_eq!(mode.old_mode, Some(0o100644));
        assert_eq!(mode.new_mode, Some(0o100755));
        let type_change = changes
            .files
            .iter()
            .find(|file| file.path == b"type.txt")
            .unwrap();
        assert_eq!(type_change.change_kind, FileChangeKind::TypeChanged);
        assert_eq!(type_change.old_mode, Some(0o100644));
        assert_eq!(type_change.new_mode, Some(0o120000));
        assert_eq!(type_change.old_size, Some("target\n".len() as u64));
        assert_eq!(type_change.new_size, Some("target\n".len() as u64));

        let mode_diff = file_diff(&repo, &second_id, None, b"mode.txt").unwrap();
        let DiffContent::Text(text) = &mode_diff.content else {
            panic!("expected text diff");
        };
        assert!(text.hunks.is_empty());
        let type_diff = file_diff(&repo, &second_id, None, b"type.txt").unwrap();
        assert_eq!(type_diff.change_kind, FileChangeKind::TypeChanged);
        let DiffContent::Text(text) = &type_diff.content else {
            panic!("expected text diff");
        };
        assert!(text.hunks.is_empty());
    }

    #[test]
    fn gitlinks_symlinks_and_invalid_requests_are_structured() {
        use std::process::Command;

        let dir = TempDir::new("diff-gitlinks");
        let git = |args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(&dir.path)
                .args(args)
                .output()
                .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.name", "Special Tester"]);
        git(&["config", "user.email", "specials@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(dir.path.join("anchor.txt"), "anchor\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "--no-gpg-sign", "-m", "root"]);
        let root_id = git(&["rev-parse", "HEAD"]).trim().to_owned();

        let write_blob = |name: &str, content: &str| -> String {
            fs::write(dir.path.join(name), content).unwrap();
            let oid = git(&["hash-object", "-w", name]).trim().to_owned();
            fs::remove_file(dir.path.join(name)).unwrap();
            oid
        };

        let target_a = write_blob("target-a", "first-target\n");
        git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{target_a},link"),
        ]);
        git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{root_id},sub"),
        ]);
        git(&["commit", "--no-gpg-sign", "-m", "links"]);
        let links_id = git(&["rev-parse", "HEAD"]).trim().to_owned();

        let target_b = write_blob("target-b", "second-target\n");
        git(&[
            "update-index",
            "--cacheinfo",
            &format!("120000,{target_b},link"),
        ]);
        git(&[
            "update-index",
            "--cacheinfo",
            &format!("160000,{links_id},sub"),
        ]);
        git(&["commit", "--no-gpg-sign", "-m", "links changed"]);
        let changed_id = git(&["rev-parse", "HEAD"]).trim().to_owned();

        let repo = Repository::open(&dir.path).unwrap();
        let added = repo.commit_changes(&links_id, None).unwrap();
        assert!(repo.commit_changes("not-a-commit", None).is_err());
        assert!(
            repo.commit_changes(&links_id, None)
                .unwrap()
                .files
                .iter()
                .all(|file| file.change_kind == FileChangeKind::Added)
        );
        let link = added
            .files
            .iter()
            .find(|file| file.path == b"link")
            .unwrap();
        assert_eq!(link.old_mode, None);
        assert_eq!(link.new_mode, Some(0o120000));
        assert_eq!(link.new_size, Some("first-target\n".len() as u64));
        let sub = added.files.iter().find(|file| file.path == b"sub").unwrap();
        assert_eq!(sub.old_mode, None);
        assert_eq!(sub.new_mode, Some(0o160000));
        assert_eq!(sub.new_size, None);

        let sub_diff = file_diff(&repo, &links_id, None, b"sub").unwrap();
        assert_eq!(sub_diff.content, DiffContent::Submodule);
        assert_eq!(sub_diff.old_oid, None);
        assert_eq!(sub_diff.new_oid.as_deref(), Some(root_id.as_str()));

        let changed = repo.commit_changes(&changed_id, None).unwrap();
        let link_changed = changed
            .files
            .iter()
            .find(|file| file.path == b"link")
            .unwrap();
        assert_eq!(link_changed.change_kind, FileChangeKind::Modified);
        assert_eq!(link_changed.old_mode, Some(0o120000));
        assert_eq!(link_changed.new_mode, Some(0o120000));
        let sub_changed = changed
            .files
            .iter()
            .find(|file| file.path == b"sub")
            .unwrap();
        assert_eq!(sub_changed.change_kind, FileChangeKind::Modified);
        assert_eq!(sub_changed.old_mode, Some(0o160000));
        assert_eq!(sub_changed.new_mode, Some(0o160000));
        assert_eq!(sub_changed.old_oid.as_deref(), Some(root_id.as_str()));
        assert_eq!(sub_changed.new_oid.as_deref(), Some(links_id.as_str()));

        let link_diff = file_diff(&repo, &changed_id, None, b"link").unwrap();
        let DiffContent::Text(text) = &link_diff.content else {
            panic!("expected symlink text diff");
        };
        let deleted = text.hunks[0]
            .lines
            .iter()
            .find(|line| line.kind == DiffLineKind::Deletion)
            .unwrap();
        let added = text.hunks[0]
            .lines
            .iter()
            .find(|line| line.kind == DiffLineKind::Addition)
            .unwrap();
        assert_eq!(deleted.content, "first-target");
        assert_eq!(added.content, "second-target");
        let sub_diff = file_diff(&repo, &changed_id, None, b"sub").unwrap();
        assert_eq!(sub_diff.content, DiffContent::Submodule);
        assert_eq!(sub_diff.old_oid.as_deref(), Some(root_id.as_str()));
        assert_eq!(sub_diff.new_oid.as_deref(), Some(links_id.as_str()));
        assert!(file_diff(&repo, &changed_id, None, b"missing-file").is_err());
    }

    #[test]
    fn missing_git_objects_return_structured_errors() {
        use std::process::Command;

        let dir = TempDir::new("diff-missing-objects");
        let git = |args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(&dir.path)
                .args(args)
                .output()
                .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.name", "Missing Tester"]);
        git(&["config", "user.email", "missing@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        fs::write(dir.path.join("file.txt"), "content\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "--no-gpg-sign", "-m", "root"]);
        let commit_id = git(&["rev-parse", "HEAD"]).trim().to_owned();
        let blob_id = git(&["rev-parse", "HEAD:file.txt"]).trim().to_owned();

        let repo = Repository::open(&dir.path).unwrap();
        let blob_path = dir
            .path
            .join(".git/objects")
            .join(&blob_id[..2])
            .join(&blob_id[2..]);
        assert!(blob_path.exists(), "expected loose blob object");
        fs::remove_file(&blob_path).unwrap();
        assert!(matches!(
            repo.commit_changes(&commit_id, None),
            Err(GitError::Read { .. })
        ));
        assert!(matches!(
            file_diff(&repo, &commit_id, None, b"file.txt"),
            Err(GitError::Read { .. })
        ));

        let commit_path = dir
            .path
            .join(".git/objects")
            .join(&commit_id[..2])
            .join(&commit_id[2..]);
        fs::remove_file(commit_path).unwrap();
        assert!(matches!(
            repo.commit_changes(&commit_id, None),
            Err(GitError::Read { .. })
        ));
    }

    #[test]
    fn opens_unborn_repository() {
        let dir = TempDir::new("unborn");
        let _repo = init_worktree(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();
        let overview = repo.overview().unwrap();

        assert_eq!(overview.worktree.as_deref(), Some(dir.path.as_path()));
        assert_eq!(overview.git_dir, dir.path.join(".git"));
        assert!(!overview.is_bare);
        assert_eq!(
            overview.head,
            Head::Unborn {
                branch: "main".to_owned()
            }
        );
        assert!(overview.branches.is_empty());
        assert!(overview.latest_commit.is_none());
        assert!(walk_all(&repo).commits.is_empty());
    }

    #[test]
    fn opens_bare_repository() {
        let dir = TempDir::new("bare");
        let git_repo = init_bare(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        set_branch(&git_repo, "main", root);

        let repo = Repository::open(&dir.path).unwrap();
        let overview = repo.overview().unwrap();
        assert!(overview.worktree.is_none());
        assert!(overview.is_bare);
        assert_eq!(overview.git_dir, dir.path);
        assert_eq!(
            overview.head,
            Head::Branch {
                name: "main".to_owned(),
                commit: root.to_string(),
            }
        );
        assert_eq!(overview.latest_commit.unwrap().id, root.to_string());
        let history = walk_all(&repo);
        assert_eq!(history.commits.len(), 1);
        assert_eq!(history.commits[0].id, root);
    }

    #[test]
    fn opens_linked_worktree_with_separate_git_dir() {
        let root_dir = TempDir::new("linked");
        let main_path = root_dir.path.join("main");
        fs::create_dir_all(&main_path).unwrap();
        let main_repo = init_worktree(&main_path);
        let root = commit(&main_repo, "root", "A", "a@example.com", 100, &[]);
        set_branch(&main_repo, "main", root);

        let linked_path = root_dir.path.join("linked");
        fs::create_dir_all(&linked_path).unwrap();
        let private_git_dir = main_repo.git_dir().join("worktrees").join("linked");
        fs::create_dir_all(&private_git_dir).unwrap();
        fs::write(private_git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(private_git_dir.join("commondir"), "../..\n").unwrap();
        let linked_dot_git = linked_path.join(".git");
        fs::write(
            &linked_dot_git,
            format!("gitdir: {}\n", private_git_dir.display()),
        )
        .unwrap();
        fs::write(
            private_git_dir.join("gitdir"),
            format!("{}\n", linked_dot_git.display()),
        )
        .unwrap();

        let repo = Repository::open(&linked_path).unwrap();
        let overview = repo.overview().unwrap();
        assert_eq!(overview.worktree, Some(linked_path));
        assert_eq!(overview.git_dir, private_git_dir);
        assert!(!overview.is_bare);
        assert_eq!(
            overview.head,
            Head::Branch {
                name: "main".to_owned(),
                commit: root.to_string(),
            }
        );
        assert_eq!(overview.latest_commit.unwrap().id, root.to_string());
        let history = walk_all(&repo);
        assert_eq!(history.commits.len(), 1);
        assert_eq!(history.commits[0].id, root);
    }

    #[test]
    fn reads_commit_metadata_and_parents() {
        let dir = TempDir::new("metadata");
        let git_repo = init_worktree(&dir.path);
        let root = commit(
            &git_repo,
            "root subject\n\nbody line",
            "Alice",
            "alice@example.com",
            100,
            &[],
        );
        let child = commit(
            &git_repo,
            "child subject",
            "Bob",
            "bob@example.com",
            200,
            &[root],
        );
        set_branch(&git_repo, "main", child);

        let repo = Repository::open(&dir.path).unwrap();
        let overview = repo.overview().unwrap();
        let latest = overview.latest_commit.unwrap();
        assert_eq!(latest.id, child.to_string());
        assert_eq!(latest.author_name, "Bob");
        assert_eq!(latest.author_email, "bob@example.com");
        assert_eq!(latest.author_timestamp, 200);
        assert_eq!(latest.committer_name, "Committer");
        assert_eq!(latest.committer_email, "committer@example.com");
        assert_eq!(latest.timestamp, 200);

        let history = walk_all(&repo);
        assert_eq!(history.commits.len(), 2);
        let child_details = repo.commit_details(&child.to_string()).unwrap();
        assert_eq!(child_details.message, "child subject");
        assert_eq!(child_details.parent_ids, vec![root.to_string()]);
        let root_details = repo.commit_details(&root.to_string()).unwrap();
        assert_eq!(root_details.author_name, "Alice");
        assert_eq!(root_details.author_email, "alice@example.com");
        assert_eq!(root_details.author_timestamp, 100);
        assert_eq!(root_details.committer_name, "Committer");
        assert_eq!(root_details.message, "root subject\n\nbody line");
        assert_eq!(root_details.timestamp, 100);
        assert!(root_details.parent_ids.is_empty());
        assert_eq!(history.authors.len(), 2);
    }

    #[test]
    fn handles_detached_head() {
        let dir = TempDir::new("detached");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let child = commit(&git_repo, "child", "A", "a@example.com", 200, &[root]);
        set_branch(&git_repo, "main", child);
        set_ref(&git_repo, "HEAD", root);

        let repo = Repository::open(&dir.path).unwrap();
        let overview = repo.overview().unwrap();
        assert_eq!(
            overview.head,
            Head::Detached {
                commit: root.to_string()
            }
        );
        assert_eq!(
            overview.branches,
            vec![Branch {
                name: "main".to_owned(),
                kind: BranchKind::Local,
                commit: child.to_string(),
            }]
        );
        assert_eq!(overview.latest_commit.unwrap().id, root.to_string());

        let history = walk_all(&repo);
        assert_eq!(history.commits.len(), 2);
        let ids: BTreeSet<String> = history
            .commits
            .iter()
            .map(|commit| commit.id.to_string())
            .collect();
        assert!(ids.contains(&root.to_string()));
        assert!(ids.contains(&child.to_string()));
    }

    #[test]
    fn orders_history_with_head_first_and_parents_after_children() {
        let dir = TempDir::new("order");
        let (_git_repo, ids) = merge_fixture(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();
        let history = walk_all(&repo);
        assert_eq!(history.commits.len(), 4);
        assert_eq!(history.commits[0].id, ids.merge);
        let merge = repo.commit_details(&ids.merge.to_string()).unwrap();
        assert_eq!(merge.timestamp, 400);
        assert_eq!(merge.message, "merge feature");
        assert_eq!(merge.parent_ids.len(), 2);
        for (index, commit) in history.commits.iter().enumerate() {
            let start = commit.first_parent as usize;
            let end = start + commit.parent_count as usize;
            for &parent in &history.parents[start..end] {
                assert!(parent as usize > index);
            }
        }
        let feature_index = history
            .commits
            .iter()
            .position(|commit| commit.id == ids.feature)
            .unwrap();
        assert!(feature_index > 0);
    }

    #[test]
    fn equal_timestamps_have_deterministic_order() {
        let dir = TempDir::new("ties");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let a = commit(&git_repo, "a", "A", "a@example.com", 200, &[root]);
        let b = commit(&git_repo, "b", "A", "a@example.com", 200, &[root]);
        set_branch(&git_repo, "branch-a", a);
        set_branch(&git_repo, "branch-b", b);
        set_ref(&git_repo, "HEAD", root);

        let repo = Repository::open(&dir.path).unwrap();
        let first = walk_all(&repo);
        let second = walk_all(&repo);
        assert_eq!(first, second);
        assert_eq!(first.commits.len(), 3);
        let a_index = first
            .commits
            .iter()
            .position(|commit| commit.id == a)
            .unwrap();
        let b_index = first
            .commits
            .iter()
            .position(|commit| commit.id == b)
            .unwrap();
        let (expected_first, expected_second) = if a.as_slice() < b.as_slice() {
            (a_index, b_index)
        } else {
            (b_index, a_index)
        };
        assert_eq!((expected_first, expected_second), (0, 1));
    }

    #[test]
    fn history_includes_branch_tips_beyond_head() {
        let dir = TempDir::new("all-branches");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let main = commit(&git_repo, "main", "A", "a@example.com", 200, &[root]);
        let other = commit(&git_repo, "other", "B", "b@example.com", 150, &[root]);
        let remote = commit(&git_repo, "remote", "C", "c@example.com", 120, &[root]);
        set_branch(&git_repo, "main", main);
        set_branch(&git_repo, "feature", other);
        set_ref(&git_repo, "refs/remotes/origin/topic", remote);
        let repo = Repository::open(&dir.path).unwrap();
        let history = walk_all(&repo);
        let ids: BTreeSet<String> = history
            .commits
            .iter()
            .map(|commit| commit.id.to_string())
            .collect();
        assert_eq!(ids.len(), 4);
        assert!(ids.contains(&main.to_string()));
        assert!(ids.contains(&other.to_string()));
        assert!(ids.contains(&remote.to_string()));
        assert!(ids.contains(&root.to_string()));
    }

    #[test]
    fn reads_repository_created_by_git_cli() {
        use std::process::Command;

        let dir = TempDir::new("git-cli");
        let git = |args: &[&str], timestamp: Option<i64>| -> String {
            let mut command = Command::new("git");
            command.current_dir(&dir.path).args(args);
            if let Some(timestamp) = timestamp {
                let date = format!("@{timestamp} +0000");
                command
                    .env("GIT_AUTHOR_DATE", &date)
                    .env("GIT_COMMITTER_DATE", &date);
            }
            let output = command
                .output()
                .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
            assert!(
                output.status.success(),
                "git {args:?} failed: {}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };
        let commit_all = |message: &str, timestamp: i64| {
            git(&["add", "-A"], None);
            git(&["commit", "--no-gpg-sign", "-m", message], Some(timestamp));
        };

        git(&["init", "-b", "main"], None);
        git(&["config", "user.name", "Real Git"], None);
        git(&["config", "user.email", "real@example.com"], None);
        git(&["config", "commit.gpgsign", "false"], None);
        git(&["config", "core.autocrlf", "false"], None);

        fs::write(dir.path.join("root.txt"), "root").unwrap();
        commit_all("root commit", 100);
        let root_id = git(&["rev-parse", "HEAD"], None).trim().to_owned();

        git(&["checkout", "-b", "feature"], None);
        fs::write(dir.path.join("feature.txt"), "feature").unwrap();
        commit_all("feature work", 250);
        let feature_id = git(&["rev-parse", "HEAD"], None).trim().to_owned();

        git(&["checkout", "main"], None);
        fs::write(dir.path.join("main.txt"), "main").unwrap();
        commit_all("main work", 150);
        let main_id = git(&["rev-parse", "HEAD"], None).trim().to_owned();

        git(
            &["merge", "--no-ff", "-m", "merge feature", "feature"],
            Some(400),
        );
        let merge_id = git(&["rev-parse", "HEAD"], None).trim().to_owned();
        git(&["update-ref", "refs/remotes/origin/main", "HEAD"], None);
        git(
            &["update-ref", "refs/remotes/origin/feature", "feature"],
            None,
        );
        git(
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
            None,
        );

        let repo = Repository::open(&dir.path).unwrap();
        let overview = repo.overview().unwrap();
        assert_eq!(overview.worktree, Some(dir.path.clone()));
        assert_eq!(overview.git_dir, dir.path.join(".git"));
        assert!(!overview.is_bare);
        assert_eq!(
            overview.head,
            Head::Branch {
                name: "main".to_owned(),
                commit: merge_id.clone(),
            }
        );
        let latest = overview.latest_commit.unwrap();
        assert_eq!(latest.id, merge_id);
        assert_eq!(latest.author_name, "Real Git");
        assert_eq!(latest.message.trim(), "merge feature");
        assert_eq!(latest.parent_ids, vec![main_id.clone(), feature_id.clone()]);

        let history = walk_all(&repo);
        let ids: BTreeSet<String> = history
            .commits
            .iter()
            .map(|commit| commit.id.to_string())
            .collect();
        assert_eq!(ids.len(), 4);
        for id in [&merge_id, &feature_id, &main_id, &root_id] {
            assert!(ids.contains(id));
        }
        let ref_names: BTreeSet<&str> =
            history.refs.iter().map(|(name, _)| name.as_str()).collect();
        for name in ["main", "feature", "origin/main", "origin/feature"] {
            assert!(ref_names.contains(name));
        }
    }

    #[test]
    fn commit_subject_reads_only_the_first_message_line() {
        let dir = TempDir::new("subject");
        let inner = init_worktree(&dir.path);
        let id = commit(
            &inner,
            "first line\r\n\r\nbody line\nsecond body",
            "Alice",
            "alice@example.com",
            123,
            &[],
        );
        set_branch(&inner, "main", id);
        let repo = Repository::open(&dir.path).unwrap();
        assert_eq!(repo.commit_subject(&id.to_string()).unwrap(), "first line");
    }
}
