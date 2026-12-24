// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

use gix::ObjectId;

use super::{GitError, Repository};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactCommit {
    pub id: ObjectId,
    pub time: i64,
    pub author: u32,
    pub first_parent: u32,
    pub parent_count: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullHistory {
    pub commits: Vec<CompactCommit>,
    pub parents: Vec<u32>,
    pub authors: Vec<String>,
    pub refs: Vec<(String, u32)>,
}

struct RawCommit {
    time: i64,
    author: String,
    parents: Vec<ObjectId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Ready {
    priority: u8,
    time: i64,
    id: ObjectId,
    raw_idx: usize,
}

impl PartialOrd for Ready {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ready {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then_with(|| self.time.cmp(&other.time))
            .then_with(|| other.id.as_slice().cmp(self.id.as_slice()))
    }
}

impl Repository {
    pub fn walk_all(
        &self,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize),
    ) -> Result<FullHistory, GitError> {
        self.walk_all_internal(cancel, progress, None)
    }

    pub(crate) fn walk_all_with_updates(
        &self,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize),
        update: Option<&mut dyn FnMut(&FullHistory)>,
    ) -> Result<FullHistory, GitError> {
        if update.is_none() {
            return self.walk_all(cancel, progress);
        }
        self.walk_all_internal(cancel, progress, update)
    }

    fn walk_all_internal(
        &self,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(usize),
        mut update: Option<&mut dyn FnMut(&FullHistory)>,
    ) -> Result<FullHistory, GitError> {
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err(GitError::Canceled);
        }

        let mut seeds: Vec<ObjectId> = Vec::new();
        let mut refs_raw: Vec<(String, ObjectId)> = Vec::new();
        let mut seed_priority: HashMap<ObjectId, u8> = HashMap::new();

        let mut head = self
            .inner
            .head()
            .map_err(|err| read_error("failed to read HEAD", err))?;
        if !head.is_unborn() {
            let commit = head
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve HEAD commit", err))?;
            let id = commit.id().detach();
            seeds.push(id);
            seed_priority.insert(id, 3);
        }

        let references = self
            .inner
            .references()
            .map_err(|err| read_error("failed to list references", err))?;

        let mut local_refs = Vec::new();
        for item in references
            .local_branches()
            .map_err(|err| read_error("failed to list local branches", err))?
        {
            let mut reference =
                item.map_err(|err| read_error("failed to read local branch", err))?;
            let name = reference.name().shorten().to_string();
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve local branch commit", err))?;
            local_refs.push((name, commit.id().detach()));
        }
        local_refs.sort_by(|a, b| a.0.cmp(&b.0));

        let mut remote_refs = Vec::new();
        for item in references
            .remote_branches()
            .map_err(|err| read_error("failed to list remote branches", err))?
        {
            let mut reference =
                item.map_err(|err| read_error("failed to read remote branch", err))?;
            if reference.target().try_id().is_none() {
                continue;
            }
            let name = reference.name().shorten().to_string();
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve remote branch commit", err))?;
            remote_refs.push((name, commit.id().detach()));
        }
        remote_refs.sort_by(|a, b| a.0.cmp(&b.0));

        let mut tag_refs = Vec::new();
        for item in references
            .tags()
            .map_err(|err| read_error("failed to list tags", err))?
        {
            let mut reference = item.map_err(|err| read_error("failed to read tag", err))?;
            let name = reference.name().shorten().to_string();
            let commit = reference
                .peel_to_commit()
                .map_err(|err| read_error("failed to resolve tag commit", err))?;
            tag_refs.push((name, commit.id().detach()));
        }
        tag_refs.sort_by(|a, b| a.0.cmp(&b.0));

        for (name, id) in local_refs.into_iter().chain(remote_refs).chain(tag_refs) {
            seeds.push(id);
            seed_priority
                .entry(id)
                .and_modify(|p| *p = (*p).max(2))
                .or_insert(2);
            refs_raw.push((name, id));
        }

        let mut raw: HashMap<ObjectId, RawCommit> = HashMap::new();
        let mut stack = seeds;
        stack.reverse();
        let mut next_update = 256usize;
        while let Some(id) = stack.pop() {
            if cancel.load(AtomicOrdering::Relaxed) {
                return Err(GitError::Canceled);
            }
            if raw.contains_key(&id) {
                continue;
            }
            let commit = match self.inner.find_commit(id) {
                Ok(commit) => commit,
                Err(err) if err.is_not_found() => continue,
                Err(err) => return Err(read_error("failed to read commit", err)),
            };
            let time = commit
                .time()
                .map_err(|err| read_error("failed to read commit time", err))?
                .seconds;
            let author = commit
                .author()
                .map_err(|err| read_error("failed to read commit author", err))?;
            let author = format!("{} <{}>", author.name, author.email);
            let mut parents = Vec::new();
            for parent in commit.parent_ids() {
                let parent_id = parent.detach();
                parents.push(parent_id);
                stack.push(parent_id);
            }
            raw.insert(
                id,
                RawCommit {
                    time,
                    author,
                    parents,
                },
            );
            progress(raw.len());
            if let Some(callback) = update.as_deref_mut()
                && raw.len() >= next_update
            {
                let snapshot = build_history(&raw, &refs_raw, &seed_priority, cancel)?;
                callback(&snapshot);
                next_update = (raw.len() * 5 / 4).max(raw.len() + 256);
            }
        }

        let history = build_history(&raw, &refs_raw, &seed_priority, cancel)?;
        progress(history.commits.len());
        Ok(history)
    }
}

fn build_history(
    raw: &HashMap<ObjectId, RawCommit>,
    refs_raw: &[(String, ObjectId)],
    seed_priority: &HashMap<ObjectId, u8>,
    cancel: &AtomicBool,
) -> Result<FullHistory, GitError> {
    if cancel.load(AtomicOrdering::Relaxed) {
        return Err(GitError::Canceled);
    }
    let present: HashSet<ObjectId> = raw.keys().copied().collect();
    let mut ids: Vec<ObjectId> = raw.keys().copied().collect();
    ids.sort_unstable_by(|a, b| a.as_slice().cmp(b.as_slice()));
    let n = ids.len();
    let id_to_raw: HashMap<ObjectId, usize> = ids
        .iter()
        .enumerate()
        .map(|(index, &id)| (id, index))
        .collect();

    let mut parents_raw: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut child_counts = vec![0usize; n];
    let mut priorities = vec![0u8; n];
    for (raw_idx, id) in ids.iter().enumerate() {
        priorities[raw_idx] = seed_priority.get(id).copied().unwrap_or(0);
        let parents: Vec<usize> = raw[id]
            .parents
            .iter()
            .filter(|parent| present.contains(*parent))
            .map(|parent| id_to_raw[parent])
            .collect();
        for &parent in &parents {
            child_counts[parent] += 1;
        }
        parents_raw[raw_idx] = parents;
    }

    let mut ready = BinaryHeap::new();
    for raw_idx in 0..n {
        if child_counts[raw_idx] == 0 {
            let id = ids[raw_idx];
            ready.push(Ready {
                priority: priorities[raw_idx],
                time: raw[&id].time,
                id,
                raw_idx,
            });
        }
    }

    let mut order = Vec::with_capacity(n);
    while let Some(next) = ready.pop() {
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err(GitError::Canceled);
        }
        let raw_idx = next.raw_idx;
        order.push(raw_idx);
        let node_priority = priorities[raw_idx];
        for (parent_pos, &parent) in parents_raw[raw_idx].iter().enumerate() {
            if parent_pos == 0 && (node_priority == 3 || node_priority == 1) {
                priorities[parent] = priorities[parent].max(1);
            }
            child_counts[parent] -= 1;
            if child_counts[parent] == 0 {
                let id = ids[parent];
                ready.push(Ready {
                    priority: priorities[parent],
                    time: raw[&id].time,
                    id,
                    raw_idx: parent,
                });
            }
        }
    }

    if order.len() != n {
        return Err(GitError::Read {
            context: "failed to order commit history",
            source: Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "commit graph contains a cycle",
            )),
        });
    }

    let mut index_of_raw = vec![0u32; n];
    for (new_idx, &raw_idx) in order.iter().enumerate() {
        index_of_raw[raw_idx] = new_idx as u32;
    }

    let mut commits = Vec::with_capacity(n);
    let mut parents = Vec::new();
    let mut author_index: HashMap<String, u32> = HashMap::new();
    let mut authors: Vec<String> = Vec::new();
    for &raw_idx in &order {
        let id = ids[raw_idx];
        let commit = &raw[&id];
        let author = *author_index
            .entry(commit.author.clone())
            .or_insert_with(|| {
                authors.push(commit.author.clone());
                (authors.len() - 1) as u32
            });
        let first_parent = parents.len() as u32;
        let commit_parents = &parents_raw[raw_idx];
        for &parent in commit_parents {
            parents.push(index_of_raw[parent]);
        }
        commits.push(CompactCommit {
            id,
            time: commit.time,
            author,
            first_parent,
            parent_count: commit_parents.len() as u16,
        });
    }

    let mut refs = Vec::with_capacity(refs_raw.len());
    for (name, id) in refs_raw {
        if let Some(&raw_idx) = id_to_raw.get(id) {
            refs.push((name.clone(), index_of_raw[raw_idx]));
        }
    }

    Ok(FullHistory {
        commits,
        parents,
        authors,
        refs,
    })
}

fn read_error(context: &'static str, err: gix::Error) -> GitError {
    GitError::Read {
        context,
        source: Box::new(err),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use gix::ObjectId;
    use gix::bstr::BStr;
    use gix::refs::FullName;
    use gix::refs::transaction::{PreviousValue, RefEdit};

    use super::*;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "albero-history-{label}-{}-{id}",
                std::process::id()
            ));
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

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "History Tester")
            .env("GIT_AUTHOR_EMAIL", "history@example.com")
            .env("GIT_COMMITTER_NAME", "History Tester")
            .env("GIT_COMMITTER_EMAIL", "history@example.com")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap_or_else(|err| panic!("failed to run git {args:?}: {err}"));
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn init_git_repo(path: &Path) {
        git(path, &["init", "-b", "main"]);
        git(path, &["config", "user.name", "History Tester"]);
        git(path, &["config", "user.email", "history@example.com"]);
        git(path, &["config", "commit.gpgsign", "false"]);
    }

    fn commit_file(dir: &Path, file: &str, content: &str, message: &str) -> String {
        fs::write(dir.join(file), content).unwrap();
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "--no-gpg-sign", "-m", message]);
        git(dir, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn init_worktree(path: &Path) -> gix::Repository {
        let repo = gix::init(path).unwrap();
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        repo
    }

    fn commit(
        repo: &gix::Repository,
        message: &str,
        timestamp: i64,
        parents: &[ObjectId],
    ) -> ObjectId {
        let time = format!("{timestamp} +0000");
        let signature = gix::actor::SignatureRef {
            name: BStr::new("History Tester"),
            email: BStr::new("history@example.com"),
            time: &time,
        };
        repo.new_commit_as(
            signature,
            signature,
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
            name: BStr::new("History Tester"),
            email: BStr::new("history@example.com"),
            time,
        };
        repo.edit_references_as(Some(edit), Some(committer))
            .unwrap();
    }

    fn assert_topological(history: &FullHistory) {
        for (index, commit) in history.commits.iter().enumerate() {
            let start = commit.first_parent as usize;
            let end = start + commit.parent_count as usize;
            for &parent in &history.parents[start..end] {
                let parent = parent as usize;
                assert!(parent < history.commits.len());
                assert!(parent > index, "parent {parent} must follow child {index}");
            }
        }
    }

    #[test]
    fn walk_all_matches_rev_list_and_includes_refs_and_tags() {
        let dir = TempDir::new("refs");
        init_git_repo(&dir.path);
        let root = commit_file(&dir.path, "a.txt", "a\n", "root");
        git(&dir.path, &["branch", "feature"]);
        commit_file(&dir.path, "a.txt", "a2\n", "main 1");
        git(&dir.path, &["checkout", "feature"]);
        commit_file(&dir.path, "b.txt", "b\n", "feature 1");
        git(&dir.path, &["checkout", "main"]);
        git(
            &dir.path,
            &["merge", "--no-ff", "-m", "merge feature", "feature"],
        );
        let merge = git(&dir.path, &["rev-parse", "HEAD"]).trim().to_owned();
        git(&dir.path, &["tag", "v0.1", &root]);
        git(&dir.path, &["tag", "-a", "v1.0", "-m", "release", &merge]);
        git(
            &dir.path,
            &["update-ref", "refs/remotes/origin/main", &merge],
        );
        git(&dir.path, &["branch", "extra", &root]);

        let expected_count: usize = git(
            &dir.path,
            &[
                "rev-list",
                "--count",
                "HEAD",
                "--branches",
                "--remotes",
                "--tags",
            ],
        )
        .trim()
        .parse()
        .unwrap();
        let expected_ids: BTreeSet<String> = git(
            &dir.path,
            &["rev-list", "HEAD", "--branches", "--remotes", "--tags"],
        )
        .lines()
        .map(ToOwned::to_owned)
        .collect();

        let repo = Repository::open(&dir.path).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = Vec::new();
        let history = repo
            .walk_all(&cancel, &mut |count| progress.push(count))
            .unwrap();

        assert_eq!(history.commits.len(), expected_count);
        assert_eq!(progress.last().copied(), Some(expected_count));
        let actual_ids: BTreeSet<String> = history
            .commits
            .iter()
            .map(|commit| commit.id.to_string())
            .collect();
        assert_eq!(actual_ids, expected_ids);
        assert_eq!(actual_ids.len(), history.commits.len());
        assert_topological(&history);
        assert!(history.authors.len() == 1);
        for commit in &history.commits {
            assert!((commit.author as usize) < history.authors.len());
        }
        let ref_names: HashSet<&str> = history.refs.iter().map(|(name, _)| name.as_str()).collect();
        for name in ["main", "feature", "extra", "origin/main", "v0.1", "v1.0"] {
            assert!(ref_names.contains(name), "missing ref {name}");
        }
        let root_id = ObjectId::from_hex(root.as_bytes()).unwrap();
        let root_index = history
            .commits
            .iter()
            .position(|commit| commit.id == root_id)
            .unwrap();
        assert!(
            history
                .refs
                .iter()
                .any(|(name, index)| name == "v0.1" && *index as usize == root_index)
        );
    }

    #[test]
    fn walk_all_includes_refs_when_head_is_detached() {
        let dir = TempDir::new("detached");
        init_git_repo(&dir.path);
        commit_file(&dir.path, "a.txt", "a\n", "root");
        git(&dir.path, &["checkout", "-b", "other"]);
        commit_file(&dir.path, "b.txt", "b\n", "other");
        git(&dir.path, &["tag", "-a", "other-tag", "-m", "tag"]);
        git(&dir.path, &["checkout", "main"]);
        git(&dir.path, &["checkout", "--detach", "HEAD"]);

        let expected_count: usize = git(
            &dir.path,
            &[
                "rev-list",
                "--count",
                "HEAD",
                "--branches",
                "--remotes",
                "--tags",
            ],
        )
        .trim()
        .parse()
        .unwrap();
        let repo = Repository::open(&dir.path).unwrap();
        let cancel = AtomicBool::new(false);
        let history = repo.walk_all(&cancel, &mut |_| {}).unwrap();
        assert_eq!(history.commits.len(), expected_count);
        assert_topological(&history);
        assert!(
            history
                .refs
                .iter()
                .any(|(name, _)| name == "other" || name == "other-tag")
        );
    }

    #[test]
    fn walk_all_orders_branch_newer_than_head_and_bad_dates() {
        let dir = TempDir::new("topo");
        let gix_repo = init_worktree(&dir.path);
        let root = commit(&gix_repo, "root", 500, &[]);
        let head = commit(&gix_repo, "head", 400, &[root]);
        let newer = commit(&gix_repo, "newer", 100, &[head]);
        set_ref(&gix_repo, "refs/heads/main", head);
        set_ref(&gix_repo, "refs/heads/future", newer);
        let repo = Repository::open(&dir.path).unwrap();

        let history = repo.walk_all(&AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_topological(&history);
        let head_index = history
            .commits
            .iter()
            .position(|commit| commit.id == head)
            .unwrap();
        let newer_index = history
            .commits
            .iter()
            .position(|commit| commit.id == newer)
            .unwrap();
        let root_index = history
            .commits
            .iter()
            .position(|commit| commit.id == root)
            .unwrap();
        assert!(newer_index < head_index);
        assert!(head_index < root_index);
        assert_ne!(head_index, 0);
    }

    #[test]
    fn walk_all_treats_missing_parent_as_root() {
        let dir = TempDir::new("shallow");
        let gix_repo = init_worktree(&dir.path);
        let root = commit(&gix_repo, "root", 100, &[]);
        let child = commit(&gix_repo, "child", 200, &[root]);
        set_ref(&gix_repo, "refs/heads/main", child);
        let root_hex = root.to_string();
        let root_path = gix_repo
            .git_dir()
            .join("objects")
            .join(&root_hex[..2])
            .join(&root_hex[2..]);
        fs::remove_file(root_path).unwrap();
        let repo = Repository::open(&dir.path).unwrap();

        let history = repo.walk_all(&AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!(history.commits.len(), 1);
        assert_eq!(history.commits[0].id, child);
        assert_eq!(history.commits[0].parent_count, 0);
        assert!(history.parents.is_empty());
    }

    #[test]
    fn walk_all_respects_cancellation() {
        let dir = TempDir::new("cancel");
        let gix_repo = init_worktree(&dir.path);
        let root = commit(&gix_repo, "root", 100, &[]);
        let child = commit(&gix_repo, "child", 200, &[root]);
        set_ref(&gix_repo, "refs/heads/main", child);
        let repo = Repository::open(&dir.path).unwrap();

        let cancel = AtomicBool::new(true);
        assert!(matches!(
            repo.walk_all(&cancel, &mut |_| {}),
            Err(GitError::Canceled)
        ));

        let cancel = AtomicBool::new(false);
        let result = repo.walk_all(&cancel, &mut |_| {
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(matches!(result, Err(GitError::Canceled)));
    }
}
