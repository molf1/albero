# Albero

Albero visualizes the history of a Git repository as a living tree.

## Status

Read-only local Git history viewer. Albero automatically detects and opens
the Git repository from the process working directory, then browses
paginated commit history with a deterministic commit graph and inspects
selected commits, changed files, and unified diffs. Use Refresh to reload
the current HEAD snapshot.

All Git access is read-only and limited to SHA-1 repositories. Formatted
patches, branch operations, and write actions are not implemented.

## Requirements

- Stable Rust 1.95 or newer
- OpenGL-capable desktop environment
- On Windows with the GNU toolchain: GNU binutils (`as`, `dlltool`) on `PATH`
- For tests: Git CLI on `PATH` (one test creates a real repository)

## Run

From a Git repository directory:

```bash
cd /path/to/repository
albero
```

Albero automatically detects the repository from the current working
directory. Launching outside a repository displays the welcome screen. To
inspect another repository, close Albero and relaunch it from that
repository's directory.

For local development, run `cargo run` from the Albero project directory or
invoke the built binary from a repository directory.

## Checks

```bash
cargo fmt --check
cargo check
cargo test
```
