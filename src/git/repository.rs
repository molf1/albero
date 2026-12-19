use std::path::{Path, PathBuf};

use gix::revision::walk::{CommitTimeOrder, Sorting};

use super::{Branch, BranchKind, Commit, CommitBatch, GitError, Head, RepositoryOverview};

#[allow(dead_code)]
pub const MAX_HISTORY_BATCH: usize = 200;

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

    /// Returns up to `limit` commits reachable from HEAD in newest-first committer-time order.
    ///
    /// `limit` is capped at [`MAX_HISTORY_BATCH`]. Commits with equal committer timestamps have
    /// unspecified relative order. This is an initial batch, not a pagination API: `has_more`
    /// reports whether at least one reachable commit was omitted, and no cursor is provided.
    #[allow(dead_code)]
    pub fn history(&self, limit: usize) -> Result<CommitBatch, GitError> {
        let limit = limit.min(MAX_HISTORY_BATCH);
        let mut head = self
            .inner
            .head()
            .map_err(|err| read_error("failed to read HEAD", err))?;
        if head.is_unborn() {
            return Ok(CommitBatch {
                commits: Vec::new(),
                has_more: false,
            });
        }

        let head_id = head
            .peel_to_commit()
            .map_err(|err| read_error("failed to resolve HEAD commit", err))?
            .id()
            .detach();
        let walk = self
            .inner
            .rev_walk([head_id])
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()
            .map_err(|err| read_error("failed to start history walk", err))?;

        let mut commits = Vec::with_capacity(limit);
        let mut has_more = false;
        for item in walk {
            if commits.len() == limit {
                has_more = true;
                break;
            }
            let info = item.map_err(|err| read_error("failed to walk commit history", err))?;
            let commit = info
                .object()
                .map_err(|err| read_error("failed to read commit", err))?;
            commits.push(commit_to_model(&commit)?);
        }
        Ok(CommitBatch { commits, has_more })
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

fn short_ref_name(name: &gix::refs::FullNameRef) -> String {
    name.shorten().to_string()
}

fn commit_to_model(commit: &gix::Commit<'_>) -> Result<Commit, GitError> {
    let author = commit
        .author()
        .map_err(|err| read_error("failed to read commit author", err))?;
    let author_name = author.name.to_string();
    let author_email = author.email.to_string();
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
        repo.edit_reference(edit).unwrap();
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
    fn equal_timestamps_have_unspecified_relative_order() {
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

        let actual_ids: BTreeSet<String> = batch
            .commits
            .iter()
            .map(|commit| commit.id.clone())
            .collect();
        let expected_ids = BTreeSet::from([
            merge.to_string(),
            main.to_string(),
            feature.to_string(),
            root.to_string(),
        ]);
        assert_eq!(actual_ids, expected_ids);

        let partial = repo.history(2).unwrap();
        assert_eq!(partial.commits.len(), 2);
        assert_eq!(partial.commits[0].id, merge.to_string());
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
}
