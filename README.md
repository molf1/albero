# Albero

Albero visualizes the history of a Git repository as a living tree.

## Status

Read-only local Git history viewer. Albero automatically detects and opens
the Git repository from the process working directory, then browses
paginated commit history with a deterministic commit graph and inspects
selected commits, changed files, and unified diffs. Select a commit to open
its details.

All Git access is read-only and limited to SHA-1 repositories. Formatted
patches, branch operations, and write actions are not implemented.

## Requirements

- Stable Rust 1.95 or newer
- OpenGL-capable desktop environment (for the separate window fallback)
- Windows Terminal 1.22+ (Sixel) or Kitty for inline terminal rendering; terminals
  that support the Kitty graphics protocol (Kitty, or Windows Terminal builds with
  Kitty graphics support) are detected automatically and use it before Sixel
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

In Windows Terminal or Kitty, Albero renders inline in the current tab and
delegates window controls to the terminal. In unsupported terminals, or when
launched without one (for example from Explorer), it opens a separate
borderless window that is dragged from the top edge and closed with the subtle
controls in the top-right corner.

Use `--window` to force the separate window, or `--sixel` / `--kitty` to force
a terminal backend.

For local development, run `cargo run` from the Albero project directory or
invoke the built binary from a repository directory.

## Checks

```bash
cargo fmt --check
cargo check
cargo test
```
