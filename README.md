# Albero

Albero visualizes the history of a Git repository as a living tree.

## Status

M0: project foundation. The application opens a placeholder window only;
Git integration and tree visualization are not implemented yet.

## Requirements

- Stable Rust 1.95 or newer
- OpenGL-capable desktop environment
- On Windows with the GNU toolchain: GNU binutils (`as`, `dlltool`) on `PATH`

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
