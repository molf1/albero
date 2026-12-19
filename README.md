# Albero

Albero visualizes the history of a Git repository as a living tree.

## Status

M1: read-only local Git integration. Enter a path to a Git repository
(worktree, `.git` directory, or bare repository) and open it to see its
worktree/Git directory, HEAD state, local and remote branches, and latest
commit. All Git access is read-only and limited to SHA-1 repositories.

Commit history is exposed internally as bounded, cursor-based newest-first
pages (maximum 200 commits per page); history UI and tree visualization are
not implemented yet.

## Requirements

- Stable Rust 1.95 or newer
- OpenGL-capable desktop environment
- On Windows with the GNU toolchain: GNU binutils (`as`, `dlltool`) on `PATH`
- For tests: Git CLI on `PATH` (one test creates a real repository)

## Run

```bash
cargo run
```

## Checks

```bash
cargo fmt --check
cargo check
cargo test
```
