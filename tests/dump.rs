// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use gix::bstr::BStr;
use gix::refs::FullName;
use gix::refs::transaction::{PreviousValue, RefEdit};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("albero-dump-{label}-{}-{id}", std::process::id()));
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

fn init_repo(path: &Path, count: usize) {
    let repo = gix::init(path).unwrap();
    fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let mut parent = None;
    let mut last = None;
    for index in 0..count {
        let time = format!("{} +0000", 1000 + index);
        let signature = gix::actor::SignatureRef {
            name: BStr::new("Author"),
            email: BStr::new("author@example.com"),
            time: &time,
        };
        let parents: Vec<_> = parent.into_iter().collect();
        let commit = repo
            .new_commit_as(
                signature,
                signature,
                format!("commit {index}"),
                repo.empty_tree().id,
                parents,
            )
            .unwrap();
        parent = Some(commit.id);
        last = Some(commit.id);
    }
    let last = last.unwrap();
    let full: FullName = "refs/heads/main".try_into().unwrap();
    let edit = RefEdit::update(full, last, PreviousValue::Any, "");
    let time = "0 +0000";
    let committer = gix::actor::SignatureRef {
        name: BStr::new("Author"),
        email: BStr::new("author@example.com"),
        time,
    };
    repo.edit_references_as(Some(edit), Some(committer))
        .unwrap();
}

fn run_dump(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_albero"))
        .args(args)
        .current_dir(directory)
        .env("XDG_CONFIG_HOME", directory.join("xdg-config"))
        .env_remove("ALBERO_CONFIG")
        .output()
        .unwrap()
}

#[test]
fn dump_of_temporary_repo_shows_name_and_commit_count() {
    let temp = TempDir::new("repo");
    let repo = temp.path.join("sample-repo");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo, 3);
    let output = run_dump(&repo, &["--dump", "80x24"]);
    assert!(
        output.status.success(),
        "dump failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("sample-repo"),
        "missing repo name:\n{stdout}"
    );
    assert!(
        stdout.contains("3 commits"),
        "missing commit count:\n{stdout}"
    );
}

#[test]
fn dump_outside_a_repo_fails_cleanly() {
    let temp = TempDir::new("outside");
    let output = run_dump(&temp.path, &["--dump", "80x24"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not a git repository"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}
