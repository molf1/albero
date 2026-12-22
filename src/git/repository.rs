use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};
use std::path::{Path, PathBuf};

use gix::ObjectId;
use gix::objs::TreeRefIter;
use gix::objs::tree::EntryMode;

use super::diff::{
    ChangedFile, CommitChanges, DiffComparison, DiffContent, DiffLimit, FileChangeKind, FileDiff,
    MAX_CHANGED_FILES, MAX_DIFF_BLOB_BYTES, build_text_diff_cancellable,
};
use super::{
    Branch, BranchKind, Commit, CommitBatch, CommitPage, GitError, Head, HistoryCursor,
    RepositoryOverview,
};

#[allow(dead_code)]
pub const MAX_HISTORY_BATCH: usize = 200;

const CURSOR_MAGIC: [u8; 4] = *b"ALBC";
const CURSOR_VERSION: u8 = 1;
const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
const FRONTIER_ENTRY_BYTES: usize = 20 + 8 + 1;
const EMITTED_ENTRY_BYTES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FrontierEntry {
    timestamp: i64,
    id: ObjectId,
    priority: u8,
}

impl PartialOrd for FrontierEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FrontierEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then_with(|| self.timestamp.cmp(&other.timestamp))
            .then_with(|| other.id.as_slice().cmp(self.id.as_slice()))
    }
}

struct DecodedCursor {
    repo_tag: u64,
    head_id: ObjectId,
    last_timestamp: Option<i64>,
    frontier: Vec<FrontierEntry>,
    emitted_tie: Vec<ObjectId>,
}

pub struct Repository {
    inner: gix::Repository,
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
            latest_commit,
        })
    }

    /// Returns one page of commits reachable from HEAD in newest-first committer-time order.
    ///
    /// Pass `None` to start at HEAD, or a previous page's `next_cursor` to continue. `limit` is
    /// capped at [`MAX_HISTORY_BATCH`]. Commits with equal committer timestamps tie-break
    /// deterministically by commit id within the traversal frontier.
    ///
    /// A cursor is bound to the repository and the HEAD commit it was created for. If either
    /// changes, [`GitError::IncompatibleCursor`] is returned instead of mixing histories.
    pub fn history_page(
        &self,
        cursor: Option<HistoryCursor>,
        limit: usize,
    ) -> Result<CommitPage, GitError> {
        let limit = limit.min(MAX_HISTORY_BATCH);
        let repo_tag = self.repository_tag();
        let head_commit = self.head_commit()?;
        let head_id = head_commit.as_ref().map(|commit| commit.id().detach());

        let (mut frontier, mut emitted_tie, mut last_timestamp, snapshot_head) = match cursor {
            None => match head_commit {
                None => {
                    return Ok(CommitPage {
                        commits: Vec::new(),
                        next_cursor: None,
                        has_more: false,
                    });
                }
                Some(commit) => {
                    let id = commit.id().detach();
                    let mut frontier = BinaryHeap::new();
                    let mut seeds = HashSet::new();
                    for seed_id in self.history_seed_commits(&commit)? {
                        if !seeds.insert(seed_id) {
                            continue;
                        }
                        let seed = if seed_id == id {
                            None
                        } else {
                            Some(
                                self.inner
                                    .find_commit(seed_id)
                                    .map_err(|err| read_error("failed to read branch tip", err))?,
                            )
                        };
                        let timestamp = match &seed {
                            Some(seed) => {
                                seed.time()
                                    .map_err(|err| read_error("failed to read commit time", err))?
                                    .seconds
                            }
                            None => {
                                commit
                                    .time()
                                    .map_err(|err| read_error("failed to read commit time", err))?
                                    .seconds
                            }
                        };
                        frontier.push(FrontierEntry {
                            timestamp,
                            id: seed_id,
                            priority: if seed_id == id { 3 } else { 2 },
                        });
                    }
                    (frontier, HashSet::new(), None, id)
                }
            },
            Some(cursor) => {
                let decoded = decode_cursor(cursor.token())?;
                if decoded.repo_tag != repo_tag {
                    return Err(GitError::IncompatibleCursor(
                        "cursor belongs to a different repository",
                    ));
                }
                let Some(current_head) = head_id else {
                    return Err(GitError::IncompatibleCursor(
                        "repository HEAD is now unborn or missing",
                    ));
                };
                if decoded.head_id != current_head {
                    return Err(GitError::IncompatibleCursor(
                        "repository HEAD has changed since the cursor was created",
                    ));
                }
                let mut frontier = BinaryHeap::with_capacity(decoded.frontier.len());
                for entry in decoded.frontier {
                    frontier.push(entry);
                }
                (
                    frontier,
                    decoded.emitted_tie.into_iter().collect(),
                    decoded.last_timestamp,
                    current_head,
                )
            }
        };

        let mut seen = HashSet::with_capacity(frontier.len() + emitted_tie.len());
        seen.extend(frontier.iter().map(|entry| entry.id));
        seen.extend(emitted_tie.iter().copied());

        let mut commits = Vec::with_capacity(limit);
        while commits.len() < limit {
            let Some(entry) = frontier.pop() else {
                break;
            };
            let commit = self
                .inner
                .find_commit(entry.id)
                .map_err(|err| read_error("failed to read commit", err))?;
            let timestamp = commit
                .time()
                .map_err(|err| read_error("failed to read commit time", err))?
                .seconds;
            if timestamp != entry.timestamp {
                return Err(GitError::InvalidCursor(
                    "cursor commit timestamp does not match repository history",
                ));
            }
            if last_timestamp != Some(timestamp) {
                emitted_tie.clear();
                last_timestamp = Some(timestamp);
            }
            emitted_tie.insert(entry.id);
            let model = commit_to_model(&commit)?;

            for (parent_index, parent) in commit.parent_ids().enumerate() {
                let parent_id = parent.detach();
                if seen.insert(parent_id) {
                    let parent = self
                        .inner
                        .find_commit(parent_id)
                        .map_err(|err| read_error("failed to read parent commit", err))?;
                    let parent_timestamp = parent
                        .time()
                        .map_err(|err| read_error("failed to read parent commit time", err))?
                        .seconds;
                    let priority =
                        if parent_index == 0 && (entry.priority == 1 || entry.priority == 3) {
                            1
                        } else {
                            0
                        };
                    frontier.push(FrontierEntry {
                        timestamp: parent_timestamp,
                        id: parent_id,
                        priority,
                    });
                }
            }
            commits.push(model);
        }

        let has_more = !frontier.is_empty();
        let next_cursor = has_more.then(|| {
            HistoryCursor::new(encode_cursor(
                repo_tag,
                snapshot_head,
                last_timestamp,
                &frontier,
                &emitted_tie,
            ))
        });
        Ok(CommitPage {
            commits,
            next_cursor,
            has_more,
        })
    }

    /// Returns the first bounded history page without pagination.
    #[allow(dead_code)]
    pub fn history(&self, limit: usize) -> Result<CommitBatch, GitError> {
        let page = self.history_page(None, limit)?;
        Ok(CommitBatch {
            commits: page.commits,
            has_more: page.has_more,
        })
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

    #[allow(dead_code)]
    pub fn file_diff(
        &self,
        commit_id: &str,
        parent_index: Option<usize>,
        path: &[u8],
    ) -> Result<FileDiff, GitError> {
        self.file_diff_cancellable(commit_id, parent_index, path, &|| false)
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

    fn head_commit(&self) -> Result<Option<gix::Commit<'_>>, GitError> {
        let mut head = self
            .inner
            .head()
            .map_err(|err| read_error("failed to read HEAD", err))?;
        if head.is_unborn() {
            return Ok(None);
        }
        let commit = head
            .peel_to_commit()
            .map_err(|err| read_error("failed to resolve HEAD commit", err))?;
        Ok(Some(commit))
    }

    fn history_seed_commits(&self, head: &gix::Commit<'_>) -> Result<Vec<gix::ObjectId>, GitError> {
        let mut seeds = vec![head.id().detach()];
        let head_ref = self
            .inner
            .head()
            .map_err(|err| read_error("failed to read HEAD", err))?;
        if head_ref.is_detached() {
            return Ok(seeds);
        }
        let references = self
            .inner
            .references()
            .map_err(|err| read_error("failed to list references", err))?;
        for item in references
            .local_branches()
            .map_err(|err| read_error("failed to list local branches", err))?
        {
            let mut reference =
                item.map_err(|err| read_error("failed to read local branch", err))?;
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve local branch commit", err))?;
            seeds.push(commit.id().detach());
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
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve remote branch commit", err))?;
            seeds.push(commit.id().detach());
        }
        Ok(seeds)
    }

    fn repository_tag(&self) -> u64 {
        let path = self.inner.git_dir().to_string_lossy();
        fnv1a64(FNV_OFFSET_BASIS, path.as_bytes())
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

fn encode_cursor(
    repo_tag: u64,
    head_id: ObjectId,
    last_timestamp: Option<i64>,
    frontier: &BinaryHeap<FrontierEntry>,
    emitted_tie: &HashSet<ObjectId>,
) -> String {
    let mut frontier: Vec<FrontierEntry> = frontier.iter().copied().collect();
    frontier.sort_unstable_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.timestamp.cmp(&b.timestamp))
            .then_with(|| a.id.as_slice().cmp(b.id.as_slice()))
    });
    let mut emitted: Vec<ObjectId> = emitted_tie.iter().copied().collect();
    emitted.sort_unstable_by(|a, b| a.as_slice().cmp(b.as_slice()));

    let mut bytes = Vec::with_capacity(
        4 + 1
            + 8
            + 20
            + 1
            + 8
            + 4
            + frontier.len() * FRONTIER_ENTRY_BYTES
            + 4
            + emitted.len() * EMITTED_ENTRY_BYTES
            + 8,
    );
    bytes.extend_from_slice(&CURSOR_MAGIC);
    bytes.push(CURSOR_VERSION);
    bytes.extend_from_slice(&repo_tag.to_le_bytes());
    bytes.extend_from_slice(head_id.as_slice());
    match last_timestamp {
        Some(timestamp) => {
            bytes.push(1);
            bytes.extend_from_slice(&timestamp.to_le_bytes());
        }
        None => bytes.push(0),
    }
    bytes.extend_from_slice(&(frontier.len() as u32).to_le_bytes());
    for entry in frontier {
        bytes.extend_from_slice(entry.id.as_slice());
        bytes.extend_from_slice(&entry.timestamp.to_le_bytes());
        bytes.push(entry.priority);
    }
    bytes.extend_from_slice(&(emitted.len() as u32).to_le_bytes());
    for id in &emitted {
        bytes.extend_from_slice(id.as_slice());
    }
    let checksum = fnv1a64(FNV_OFFSET_BASIS, &bytes);
    bytes.extend_from_slice(&checksum.to_le_bytes());
    hex_encode(&bytes)
}

fn decode_cursor(token: &str) -> Result<DecodedCursor, GitError> {
    let bytes = hex_decode(token)?;
    if bytes.len() < 8 {
        return Err(GitError::InvalidCursor("history cursor is truncated"));
    }
    let (payload, checksum) = bytes.split_at(bytes.len() - 8);
    let stored = u64::from_le_bytes(
        checksum
            .try_into()
            .map_err(|_| GitError::InvalidCursor("history cursor is malformed"))?,
    );
    if fnv1a64(FNV_OFFSET_BASIS, payload) != stored {
        return Err(GitError::InvalidCursor(
            "history cursor checksum does not match",
        ));
    }

    let mut rest = payload;
    let magic = take_bytes(&mut rest, CURSOR_MAGIC.len())?;
    if magic != CURSOR_MAGIC {
        return Err(GitError::InvalidCursor(
            "history cursor has an invalid signature",
        ));
    }
    let version = take_bytes(&mut rest, 1)?[0];
    if version != CURSOR_VERSION {
        return Err(GitError::InvalidCursor(
            "history cursor version is not supported",
        ));
    }
    let repo_tag = u64::from_le_bytes(take_array(&mut rest)?);
    let head_id = read_oid(&mut rest)?;
    let last_timestamp = match take_bytes(&mut rest, 1)?[0] {
        0 => None,
        1 => Some(i64::from_le_bytes(take_array(&mut rest)?)),
        _ => {
            return Err(GitError::InvalidCursor(
                "history cursor has an invalid timestamp marker",
            ));
        }
    };

    let frontier_count = u32::from_le_bytes(take_array(&mut rest)?) as usize;
    if frontier_count == 0 {
        return Err(GitError::InvalidCursor(
            "history cursor has no continuation",
        ));
    }
    if rest.len() / FRONTIER_ENTRY_BYTES < frontier_count {
        return Err(GitError::InvalidCursor("history cursor is truncated"));
    }
    let mut frontier = Vec::with_capacity(frontier_count);
    let mut frontier_ids = HashSet::with_capacity(frontier_count);
    for _ in 0..frontier_count {
        let id = read_oid(&mut rest)?;
        let timestamp = i64::from_le_bytes(take_array(&mut rest)?);
        let priority = take_bytes(&mut rest, 1)?[0];
        if priority > 3 {
            return Err(GitError::InvalidCursor(
                "history cursor has an invalid priority",
            ));
        }
        if !frontier_ids.insert(id) {
            return Err(GitError::InvalidCursor(
                "history cursor contains duplicate frontier commits",
            ));
        }
        frontier.push(FrontierEntry {
            timestamp,
            id,
            priority,
        });
    }

    let emitted_count = u32::from_le_bytes(take_array(&mut rest)?) as usize;
    if rest.len() / EMITTED_ENTRY_BYTES < emitted_count {
        return Err(GitError::InvalidCursor("history cursor is truncated"));
    }
    let mut emitted = Vec::with_capacity(emitted_count);
    let mut emitted_ids = HashSet::with_capacity(emitted_count);
    for _ in 0..emitted_count {
        let id = read_oid(&mut rest)?;
        if !emitted_ids.insert(id) {
            return Err(GitError::InvalidCursor(
                "history cursor contains duplicate emitted commits",
            ));
        }
        if frontier_ids.contains(&id) {
            return Err(GitError::InvalidCursor(
                "history cursor has overlapping frontier and emitted commits",
            ));
        }
        emitted.push(id);
    }
    if !rest.is_empty() {
        return Err(GitError::InvalidCursor("history cursor has trailing data"));
    }
    if last_timestamp.is_some() != !emitted.is_empty() {
        return Err(GitError::InvalidCursor(
            "history cursor has inconsistent timestamp state",
        ));
    }

    Ok(DecodedCursor {
        repo_tag,
        head_id,
        last_timestamp,
        frontier,
        emitted_tie: emitted,
    })
}

fn take_bytes<'a>(rest: &mut &'a [u8], len: usize) -> Result<&'a [u8], GitError> {
    if rest.len() < len {
        return Err(GitError::InvalidCursor("history cursor is truncated"));
    }
    let (head, tail) = rest.split_at(len);
    *rest = tail;
    Ok(head)
}

fn take_array<const N: usize>(rest: &mut &[u8]) -> Result<[u8; N], GitError> {
    take_bytes(rest, N)?
        .try_into()
        .map_err(|_| GitError::InvalidCursor("history cursor is malformed"))
}

fn read_oid(rest: &mut &[u8]) -> Result<ObjectId, GitError> {
    let bytes = take_array::<20>(rest)?;
    ObjectId::try_from(&bytes[..])
        .map_err(|_| GitError::InvalidCursor("history cursor contains an invalid commit id"))
}

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(token: &str) -> Result<Vec<u8>, GitError> {
    let bytes = token.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return Err(GitError::InvalidCursor("history cursor is malformed"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let high =
            hex_nibble(pair[0]).ok_or(GitError::InvalidCursor("history cursor is malformed"))?;
        let low =
            hex_nibble(pair[1]).ok_or(GitError::InvalidCursor("history cursor is malformed"))?;
        out.push((high << 4) | low);
    }
    Ok(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn fnv1a64(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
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
    use std::sync::atomic::{AtomicU64, Ordering};

    use gix::bstr::BStr;
    use gix::hash::ObjectId;
    use gix::refs::FullName;
    use gix::refs::transaction::{PreviousValue, RefEdit};

    use super::*;
    use crate::git::DiffLineKind;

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
        root: ObjectId,
        main: ObjectId,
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
        (
            repo,
            MergeIds {
                root,
                main,
                feature,
                merge,
            },
        )
    }

    fn linear_history(
        repo: &gix::Repository,
        count: usize,
        mut timestamp: impl FnMut(usize) -> i64,
    ) -> Vec<ObjectId> {
        let mut ids = Vec::with_capacity(count);
        for index in 0..count {
            let parents: Vec<ObjectId> = ids.last().copied().into_iter().collect();
            ids.push(commit(
                repo,
                &format!("commit {index}"),
                "Alice",
                "alice@example.com",
                timestamp(index),
                &parents,
            ));
        }
        set_branch(repo, "main", *ids.last().unwrap());
        ids
    }

    fn collect_history_pages(
        repo: &Repository,
        page_size: usize,
    ) -> (Vec<Commit>, Vec<usize>, Vec<usize>) {
        assert!(page_size > 0);
        let mut commits = Vec::new();
        let mut page_lengths = Vec::new();
        let mut cursor_lengths = Vec::new();
        let mut cursor = None;
        loop {
            let page = repo.history_page(cursor.take(), page_size).unwrap();
            assert_eq!(page.has_more, page.next_cursor.is_some());
            page_lengths.push(page.commits.len());
            if let Some(next) = &page.next_cursor {
                cursor_lengths.push(next.token().len());
                cursor = Some(next.clone());
            }
            commits.extend(page.commits);
            if cursor.is_none() {
                break;
            }
            assert!(
                page_lengths.len() <= 10_000,
                "history pagination did not terminate"
            );
        }
        (commits, page_lengths, cursor_lengths)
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

        let batch = repo.history(10).unwrap();
        assert!(batch.commits.is_empty());
        assert!(!batch.has_more);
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
        assert_eq!(
            overview.head,
            Head::Branch {
                name: "main".to_owned(),
                commit: child.to_string(),
            }
        );
        let latest = overview.latest_commit.unwrap();
        assert_eq!(latest.id, child.to_string());
        assert_eq!(latest.id.len(), 40);
        assert_eq!(latest.author_name, "Bob");
        assert_eq!(latest.author_email, "bob@example.com");
        assert_eq!(latest.author_timestamp, 200);
        assert_eq!(latest.committer_name, "Committer");
        assert_eq!(latest.committer_email, "committer@example.com");
        assert_eq!(latest.timestamp, 200);

        let batch = repo.history(10).unwrap();
        assert_eq!(batch.commits.len(), 2);
        assert!(!batch.has_more);
        assert_eq!(batch.commits[0].id, child.to_string());
        assert_eq!(batch.commits[0].message, "child subject");
        assert_eq!(batch.commits[0].timestamp, 200);
        assert_eq!(batch.commits[0].parent_ids, vec![root.to_string()]);
        assert_eq!(batch.commits[1].id, root.to_string());
        assert_eq!(batch.commits[1].author_name, "Alice");
        assert_eq!(batch.commits[1].author_email, "alice@example.com");
        assert_eq!(batch.commits[1].author_timestamp, 100);
        assert_eq!(batch.commits[1].committer_name, "Committer");
        assert_eq!(batch.commits[1].message, "root subject\n\nbody line");
        assert_eq!(batch.commits[1].timestamp, 100);
        assert!(batch.commits[1].parent_ids.is_empty());
    }

    #[test]
    fn orders_history_by_commit_time_newest_first() {
        let dir = TempDir::new("ordering");
        let (_git_repo, ids) = merge_fixture(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();
        let batch = repo.history(10).unwrap();

        let actual: Vec<String> = batch
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        assert_eq!(
            actual,
            vec![
                ids.merge.to_string(),
                ids.feature.to_string(),
                ids.main.to_string(),
                ids.root.to_string(),
            ]
        );
        let timestamps: Vec<i64> = batch
            .commits
            .iter()
            .map(|commit| commit.timestamp)
            .collect();
        assert_eq!(timestamps, vec![400, 250, 150, 100]);
        assert_eq!(
            batch.commits[0].parent_ids,
            vec![ids.main.to_string(), ids.feature.to_string()]
        );
        assert!(!batch.has_more);
    }

    #[test]
    fn equal_timestamps_have_deterministic_tie_order() {
        let dir = TempDir::new("ties");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let main = commit(&git_repo, "main", "A", "a@example.com", 200, &[root]);
        let feature = commit(&git_repo, "feature", "A", "a@example.com", 200, &[root]);
        let merge = commit(
            &git_repo,
            "merge",
            "A",
            "a@example.com",
            300,
            &[main, feature],
        );
        set_branch(&git_repo, "main", merge);
        set_branch(&git_repo, "feature", feature);

        let repo = Repository::open(&dir.path).unwrap();
        let batch = repo.history(10).unwrap();
        let timestamps: Vec<i64> = batch
            .commits
            .iter()
            .map(|commit| commit.timestamp)
            .collect();
        assert_eq!(timestamps, vec![300, 200, 200, 100]);

        let (first, second) = if main < feature {
            (main, feature)
        } else {
            (feature, main)
        };
        let expected_ids = vec![
            merge.to_string(),
            first.to_string(),
            second.to_string(),
            root.to_string(),
        ];
        let actual_ids: Vec<String> = batch
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        assert_eq!(actual_ids, expected_ids);

        let partial = repo.history(2).unwrap();
        assert_eq!(partial.commits.len(), 2);
        assert_eq!(partial.commits[0].id, merge.to_string());
        assert_eq!(partial.commits[1].id, first.to_string());
        assert!(partial.has_more);
    }

    #[test]
    fn history_batch_is_bounded_and_reports_more() {
        let dir = TempDir::new("bounded");
        let (_git_repo, ids) = merge_fixture(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();

        let partial = repo.history(2).unwrap();
        assert_eq!(partial.commits.len(), 2);
        assert_eq!(partial.commits[0].id, ids.merge.to_string());
        assert_eq!(partial.commits[1].id, ids.feature.to_string());
        assert!(partial.has_more);

        let zero = repo.history(0).unwrap();
        assert!(zero.commits.is_empty());
        assert!(zero.has_more);

        let all = repo.history(4).unwrap();
        assert_eq!(all.commits.len(), 4);
        assert!(!all.has_more);
    }

    #[test]
    fn history_respects_hard_batch_cap() {
        let dir = TempDir::new("cap");
        let git_repo = init_worktree(&dir.path);
        let mut commit_ids = Vec::with_capacity(MAX_HISTORY_BATCH + 5);
        for i in 0..(MAX_HISTORY_BATCH + 5) {
            let parents: Vec<ObjectId> = commit_ids.last().copied().into_iter().collect();
            commit_ids.push(commit(
                &git_repo,
                &format!("commit {i}"),
                "A",
                "a@example.com",
                1_000 + i as i64,
                &parents,
            ));
        }
        set_branch(&git_repo, "main", *commit_ids.last().unwrap());

        let repo = Repository::open(&dir.path).unwrap();
        let batch = repo.history(usize::MAX).unwrap();
        assert_eq!(batch.commits.len(), MAX_HISTORY_BATCH);
        assert_eq!(
            batch.commits.first().unwrap().id,
            commit_ids[MAX_HISTORY_BATCH + 4].to_string()
        );
        assert_eq!(batch.commits.last().unwrap().id, commit_ids[5].to_string());
        assert!(batch.has_more);

        let page = repo.history_page(None, usize::MAX).unwrap();
        assert_eq!(page.commits.len(), MAX_HISTORY_BATCH);
        assert!(page.has_more);
        assert!(page.next_cursor.is_some());
        let rest = repo.history_page(page.next_cursor, usize::MAX).unwrap();
        assert_eq!(rest.commits.len(), 5);
        assert_eq!(rest.commits.first().unwrap().id, commit_ids[4].to_string());
        assert_eq!(rest.commits.last().unwrap().id, commit_ids[0].to_string());
        assert!(!rest.has_more);
        assert!(rest.next_cursor.is_none());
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
        let ids: BTreeSet<String> = repo
            .history(10)
            .unwrap()
            .commits
            .into_iter()
            .map(|commit| commit.id)
            .collect();
        assert_eq!(ids.len(), 4);
        assert!(ids.contains(&main.to_string()));
        assert!(ids.contains(&other.to_string()));
        assert!(ids.contains(&remote.to_string()));
        assert!(ids.contains(&root.to_string()));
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

        let batch = repo.history(10).unwrap();
        assert_eq!(batch.commits.len(), 1);
        assert_eq!(batch.commits[0].id, root.to_string());
        assert!(!batch.has_more);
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
        assert_eq!(repo.history(10).unwrap().commits.len(), 1);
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
        assert_eq!(latest.author_email, "real@example.com");
        assert_eq!(latest.message.trim(), "merge feature");
        assert_eq!(latest.parent_ids, vec![main_id.clone(), feature_id.clone()]);

        let branches: Vec<(&str, BranchKind, &str)> = overview
            .branches
            .iter()
            .map(|branch| (branch.name.as_str(), branch.kind, branch.commit.as_str()))
            .collect();
        assert_eq!(
            branches,
            vec![
                ("feature", BranchKind::Local, feature_id.as_str()),
                ("main", BranchKind::Local, merge_id.as_str()),
                ("origin/feature", BranchKind::Remote, feature_id.as_str()),
                ("origin/main", BranchKind::Remote, merge_id.as_str()),
            ]
        );

        let batch = repo.history(10).unwrap();
        let ids: Vec<&str> = batch.commits.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                merge_id.as_str(),
                feature_id.as_str(),
                main_id.as_str(),
                root_id.as_str()
            ]
        );
        assert_eq!(
            batch
                .commits
                .iter()
                .map(|c| c.timestamp)
                .collect::<Vec<_>>(),
            vec![400, 250, 150, 100]
        );
        assert!(!batch.has_more);

        let partial = repo.history(2).unwrap();
        assert_eq!(partial.commits.len(), 2);
        assert!(partial.has_more);

        let page = repo.history_page(None, 2).unwrap();
        assert_eq!(page.commits.len(), 2);
        assert!(page.has_more);
        let rest = repo.history_page(page.next_cursor, 2).unwrap();
        let rest_ids: Vec<&str> = rest.commits.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(rest_ids, vec![main_id.as_str(), root_id.as_str()]);
        assert!(!rest.has_more);
        assert!(rest.next_cursor.is_none());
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
        assert_eq!(repo.history(10).unwrap().commits.len(), 1);
    }

    #[test]
    fn history_page_handles_unborn_worktree_and_empty_bare_repository() {
        let worktree = TempDir::new("page-unborn-worktree");
        let _worktree_git = init_worktree(&worktree.path);
        let worktree_repo = Repository::open(&worktree.path).unwrap();
        let page = worktree_repo.history_page(None, 10).unwrap();
        assert!(page.commits.is_empty());
        assert!(page.next_cursor.is_none());
        assert!(!page.has_more);

        let bare = TempDir::new("page-unborn-bare");
        let _bare_git = init_bare(&bare.path);
        let bare_repo = Repository::open(&bare.path).unwrap();
        let page = bare_repo.history_page(None, usize::MAX).unwrap();
        assert!(page.commits.is_empty());
        assert!(page.next_cursor.is_none());
        assert!(!page.has_more);
    }

    #[test]
    fn history_page_paginates_linear_history_and_exhausts() {
        let dir = TempDir::new("page-linear");
        let git_repo = init_worktree(&dir.path);
        let ids = linear_history(&git_repo, 7, |index| 100 + index as i64 * 10);
        drop(git_repo);
        let repo = Repository::open(&dir.path).unwrap();
        let expected: Vec<String> = ids.iter().rev().map(ToString::to_string).collect();

        for page_size in [1, 2, 3, 7, 10] {
            let (commits, lengths, cursor_lengths) = collect_history_pages(&repo, page_size);
            let actual: Vec<String> = commits.iter().map(|commit| commit.id.clone()).collect();
            assert_eq!(actual, expected, "page size {page_size}");
            assert_eq!(lengths.iter().sum::<usize>(), ids.len());
            assert!(lengths.iter().all(|&len| len <= page_size));
            assert!(
                lengths[..lengths.len() - 1]
                    .iter()
                    .all(|&len| len == page_size)
            );
            assert!(lengths.last().copied().unwrap() > 0);
            assert_eq!(cursor_lengths.len(), lengths.len() - 1);
            assert!(cursor_lengths.iter().all(|&len| len > 0));
        }

        let zero = repo.history_page(None, 0).unwrap();
        assert!(zero.commits.is_empty());
        assert!(zero.has_more);
        let cursor = zero.next_cursor.unwrap();
        let page = repo.history_page(Some(cursor), 3).unwrap();
        let actual: Vec<String> = page
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        assert_eq!(actual, expected[..3]);
        assert!(page.has_more);
        let rest = repo.history_page(page.next_cursor, 10).unwrap();
        let actual: Vec<String> = rest
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        assert_eq!(actual, expected[3..]);
        assert!(!rest.has_more);
        assert!(rest.next_cursor.is_none());
    }

    #[test]
    fn history_page_paginates_merge_commits_and_multiple_parents() {
        let dir = TempDir::new("page-merge");
        let (_git_repo, ids) = merge_fixture(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();
        let expected = vec![
            ids.merge.to_string(),
            ids.feature.to_string(),
            ids.main.to_string(),
            ids.root.to_string(),
        ];

        for page_size in [1, 2, 3, 4, 10] {
            let (commits, _, _) = collect_history_pages(&repo, page_size);
            let actual: Vec<String> = commits.iter().map(|commit| commit.id.clone()).collect();
            assert_eq!(actual, expected, "page size {page_size}");
            assert_eq!(
                commits[0].parent_ids,
                vec![ids.main.to_string(), ids.feature.to_string()]
            );
            assert_eq!(commits[0].timestamp, 400);
            assert_eq!(commits[0].message, "merge feature");
        }
    }

    #[test]
    fn history_page_handles_detached_head() {
        let dir = TempDir::new("page-detached");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let child = commit(&git_repo, "child", "A", "a@example.com", 200, &[root]);
        set_branch(&git_repo, "main", child);
        set_ref(&git_repo, "HEAD", child);
        drop(git_repo);

        let repo = Repository::open(&dir.path).unwrap();
        let page = repo.history_page(None, 1).unwrap();
        assert_eq!(page.commits.len(), 1);
        assert_eq!(page.commits[0].id, child.to_string());
        assert!(page.has_more);
        let page = repo.history_page(page.next_cursor, 1).unwrap();
        assert_eq!(page.commits.len(), 1);
        assert_eq!(page.commits[0].id, root.to_string());
        assert!(!page.has_more);
        assert!(page.next_cursor.is_none());
    }

    #[test]
    fn history_page_tie_breaks_equal_timestamps_by_commit_id() {
        let dir = TempDir::new("page-ties");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let branch_a = commit(&git_repo, "branch a", "A", "a@example.com", 200, &[root]);
        let branch_b = commit(&git_repo, "branch b", "A", "a@example.com", 200, &[root]);
        let merge = commit(
            &git_repo,
            "merge",
            "A",
            "a@example.com",
            300,
            &[branch_a, branch_b],
        );
        set_branch(&git_repo, "main", merge);
        set_branch(&git_repo, "feature", branch_b);
        drop(git_repo);

        let (first, second) = if branch_a < branch_b {
            (branch_a, branch_b)
        } else {
            (branch_b, branch_a)
        };
        let expected = vec![
            merge.to_string(),
            first.to_string(),
            second.to_string(),
            root.to_string(),
        ];
        let repo = Repository::open(&dir.path).unwrap();
        for page_size in [1, 2, 3, 4, 10] {
            let (commits, _, _) = collect_history_pages(&repo, page_size);
            let actual: Vec<String> = commits.iter().map(|commit| commit.id.clone()).collect();
            assert_eq!(actual, expected, "page size {page_size}");
        }
    }

    #[test]
    fn history_page_equal_timestamps_across_boundaries_are_deterministic_and_unique() {
        let dir = TempDir::new("page-all-ties");
        let git_repo = init_worktree(&dir.path);
        let ids = linear_history(&git_repo, 8, |_| 100);
        drop(git_repo);
        let repo = Repository::open(&dir.path).unwrap();
        let expected: Vec<String> = ids.iter().rev().map(ToString::to_string).collect();
        for page_size in [1, 2, 3, 5, 8, 20] {
            let (commits, _, _) = collect_history_pages(&repo, page_size);
            let actual: Vec<String> = commits.iter().map(|commit| commit.id.clone()).collect();
            assert_eq!(actual, expected, "page size {page_size}");
        }

        let dir = TempDir::new("page-tie-merge");
        let git_repo = init_worktree(&dir.path);
        let root = commit(&git_repo, "root", "A", "a@example.com", 100, &[]);
        let feature = commit(&git_repo, "feature", "A", "a@example.com", 100, &[root]);
        let merge = commit(
            &git_repo,
            "merge",
            "A",
            "a@example.com",
            100,
            &[root, feature],
        );
        set_branch(&git_repo, "main", merge);
        drop(git_repo);

        let repo = Repository::open(&dir.path).unwrap();
        let full = repo.history_page(None, 10).unwrap();
        let full_ids: Vec<String> = full
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        let set: BTreeSet<String> = full_ids.iter().cloned().collect();
        assert_eq!(
            set,
            BTreeSet::from([merge.to_string(), feature.to_string(), root.to_string()])
        );
        for page_size in [1, 2] {
            let (commits, _, _) = collect_history_pages(&repo, page_size);
            let actual: Vec<String> = commits.iter().map(|commit| commit.id.clone()).collect();
            assert_eq!(actual, full_ids, "page size {page_size}");
        }
    }

    #[test]
    fn history_page_rejects_invalid_cursors() {
        let dir = TempDir::new("page-invalid-cursor");
        let (_git_repo, _ids) = merge_fixture(&dir.path);
        let repo = Repository::open(&dir.path).unwrap();
        let page = repo.history_page(None, 1).unwrap();
        let valid = page.next_cursor.unwrap();
        let token = valid.token().to_owned();

        let shortcut = token.chars().take(token.len() - 1).collect();
        let invalid = [
            String::new(),
            "not-a-cursor".to_owned(),
            token[..token.len() - 2].to_owned(),
            format!("{token}00"),
            shortcut,
        ];
        for token in invalid {
            match repo.history_page(Some(HistoryCursor::new(token)), 1) {
                Err(GitError::InvalidCursor(_)) => {}
                other => panic!("expected InvalidCursor, got {other:?}"),
            }
        }

        let mut chars: Vec<char> = token.chars().collect();
        chars[10] = if chars[10] == '0' { '1' } else { '0' };
        let tampered: String = chars.into_iter().collect();
        assert!(matches!(
            repo.history_page(Some(HistoryCursor::new(tampered)), 1),
            Err(GitError::InvalidCursor(_))
        ));

        let head_id = repo.head_commit().unwrap().unwrap().id().detach();
        let empty_frontier = encode_cursor(
            repo.repository_tag(),
            head_id,
            None,
            &std::collections::BinaryHeap::new(),
            &std::collections::HashSet::new(),
        );
        assert!(matches!(
            repo.history_page(Some(HistoryCursor::new(empty_frontier)), 1),
            Err(GitError::InvalidCursor(_))
        ));
    }

    #[test]
    fn history_page_rejects_other_repository_and_stale_cursors() {
        let dir_a = TempDir::new("page-cursor-a");
        let git_a = init_worktree(&dir_a.path);
        let ids_a = linear_history(&git_a, 4, |index| 100 + index as i64 * 10);
        let repo_a = Repository::open(&dir_a.path).unwrap();
        let page = repo_a.history_page(None, 2).unwrap();
        let cursor = page.next_cursor.unwrap();

        let dir_b = TempDir::new("page-cursor-b");
        let git_b = init_worktree(&dir_b.path);
        let _ = linear_history(&git_b, 4, |index| 100 + index as i64 * 10);
        let repo_b = Repository::open(&dir_b.path).unwrap();
        assert!(matches!(
            repo_b.history_page(Some(cursor.clone()), 2),
            Err(GitError::IncompatibleCursor(_))
        ));

        set_branch(&git_a, "unrelated", ids_a[0]);
        let page = repo_a.history_page(Some(cursor.clone()), 2).unwrap();
        assert_eq!(page.commits.len(), 2);
        assert_eq!(page.commits[0].id, ids_a[1].to_string());
        assert_eq!(page.commits[1].id, ids_a[0].to_string());

        let new_head = commit(&git_a, "new head", "A", "a@example.com", 500, &[ids_a[3]]);
        set_branch(&git_a, "main", new_head);
        assert!(matches!(
            repo_a.history_page(Some(cursor.clone()), 2),
            Err(GitError::IncompatibleCursor(_))
        ));

        fs::write(dir_a.path.join(".git/HEAD"), "ref: refs/heads/unborn\n").unwrap();
        assert!(matches!(
            repo_a.history_page(Some(cursor), 2),
            Err(GitError::IncompatibleCursor(_))
        ));
    }

    #[test]
    fn history_page_large_linear_history_stays_bounded() {
        const COUNT: usize = 1000;
        const PAGE: usize = 37;
        let dir = TempDir::new("page-large");
        let git_repo = init_worktree(&dir.path);
        let ids = linear_history(&git_repo, COUNT, |index| 1_000 + index as i64);
        drop(git_repo);
        let repo = Repository::open(&dir.path).unwrap();
        let (commits, lengths, cursor_lengths) = collect_history_pages(&repo, PAGE);

        let expected: Vec<String> = ids.iter().rev().map(ToString::to_string).collect();
        let actual: Vec<String> = commits.iter().map(|commit| commit.id.clone()).collect();
        assert_eq!(actual, expected);
        assert_eq!(lengths.len(), COUNT.div_ceil(PAGE));
        assert!(lengths[..lengths.len() - 1].iter().all(|&len| len == PAGE));
        let last = COUNT % PAGE;
        assert_eq!(
            lengths.last().copied(),
            Some(if last == 0 { PAGE } else { last })
        );
        assert!(cursor_lengths.iter().all(|&len| len <= 512));
        assert!(
            commits
                .windows(2)
                .all(|pair| pair[0].timestamp > pair[1].timestamp)
        );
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
            let diff = repo.file_diff(&second_id, None, path.as_bytes()).unwrap();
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

        let modify_diff = repo.file_diff(&second_id, None, b"modify.txt").unwrap();
        assert_eq!(modify_diff.change_kind, FileChangeKind::Modified);
        assert_eq!(modify_diff.commit_id, second_id);
        assert_eq!(modify_diff.parent_index, Some(0));
        let DiffContent::Text(text) = &modify_diff.content else {
            panic!("expected text diff");
        };
        assert_eq!(text.hunks.len(), 2);
        let no_newline_diff = repo.file_diff(&second_id, None, b"no-newline.txt").unwrap();
        let DiffContent::Text(text) = &no_newline_diff.content else {
            panic!("expected text diff");
        };
        assert!(text.new_missing_final_newline);
        assert!(!text.old_missing_final_newline);

        let binary_diff = repo.file_diff(&second_id, None, b"binary.bin").unwrap();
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

        let empty_diff = repo.file_diff(&second_id, None, b"empty-add.txt").unwrap();
        let DiffContent::Text(text) = &empty_diff.content else {
            panic!("expected text diff for empty file");
        };
        assert!(text.hunks.is_empty());

        let root_file_diff = repo.file_diff(&root_id, None, b"modify.txt").unwrap();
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
        assert!(repo.file_diff(&second_id, None, b"keep.txt").is_err());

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
        let merge_modify_diff = repo.file_diff(&merge_id, Some(1), b"modify.txt").unwrap();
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

        let mode_diff = repo.file_diff(&second_id, None, b"mode.txt").unwrap();
        let DiffContent::Text(text) = &mode_diff.content else {
            panic!("expected text diff");
        };
        assert!(text.hunks.is_empty());
        let type_diff = repo.file_diff(&second_id, None, b"type.txt").unwrap();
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

        let sub_diff = repo.file_diff(&links_id, None, b"sub").unwrap();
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

        let link_diff = repo.file_diff(&changed_id, None, b"link").unwrap();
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
        let sub_diff = repo.file_diff(&changed_id, None, b"sub").unwrap();
        assert_eq!(sub_diff.content, DiffContent::Submodule);
        assert_eq!(sub_diff.old_oid.as_deref(), Some(root_id.as_str()));
        assert_eq!(sub_diff.new_oid.as_deref(), Some(links_id.as_str()));
        assert!(repo.file_diff(&changed_id, None, b"missing-file").is_err());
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
            repo.file_diff(&commit_id, None, b"file.txt"),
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
}
