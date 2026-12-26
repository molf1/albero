```text
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀                                 MOLF1⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣰⣆⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀                                      ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣰⣿⣿⡆⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      albero                          ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⢿⡿⠁⢀⣾⡄⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      ──────────────────────────────  ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣄⠀⠀⢸⡇⠀⣾⣿⣿⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      history   every commit, one tree⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣼⣿⣆⠀⢸⡇⢠⣿⣿⠏⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      trunk     the default branch    ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⢻⣿⣟⠀⢸⣷⡿⠁⠈⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      limbs     branches and merges   ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⠏⢻⣦⢸⡟⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      inspect   commit → file → diff  ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢻⣿⡇⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      runs in   any modern terminal   ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢹⡇⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      access    read-only · offline   ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀                                      ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢸⡇⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀      "grown, not drawn"              ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣦⣶⣼⣧⣶⣴⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀                                      ⠀
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠉⠉⠉⠉⠉⠉⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀                                      ⠀
```

# Albero

## What Albero is

Albero is a read-only, offline terminal UI for Git history. The default branch is
the trunk, branches are limbs, merges arc between parents, and every commit is a
node you can inspect with its files and diff. It is a mirror of history, not a
linter: merges, side branches, and messy spots are normal. It renders with
terminal cells and colors only, so it works over SSH, in tmux, and in any modern
UTF-8 terminal.

## Install

Linux:

```sh
curl -fsSL https://molf1.github.io/albero/install.sh | sh
```

Windows:

```powershell
irm https://molf1.github.io/albero/install.ps1 | iex
```

Remove a script install with `albero uninstall`; remove a distro package with its
package manager.

## Usage

Run `albero` inside any Git repository. Flags: `--config <path>`,
`--dump <COLSxROWS>`, `--zoom <factor|max>`, `--focus <branch>`,
`register [--quiet]`, `uninstall [--quiet]`, `--version`, `--help`.

## Controls

Arrows or `hjkl` pan and navigate focused panels, `+`/`-` zoom, `n`/`p` move
between commits, `Enter` opens the inspector, `Tab` switches focus, `1`-`9`
select a merge parent, `Home`/`End`/`PageUp`/`PageDown` scroll panels, `Esc` goes
back, `R` resets the view or retries, `F1` or `t` toggles tree-only, and `q` or
`Ctrl+C` quits. Mouse drag pans, wheel zooms or scrolls, and clicks select
commits, files, parent rows, diff retries, and the minimap.

## Config

Place `albero.toml` in the repository or pass `--config <path>`. Lookup order is
`--config`, `ALBERO_CONFIG`, `./albero.toml` or `./.albero.toml`, then the global
file (`%APPDATA%\albero\config.toml` on Windows,
`$XDG_CONFIG_HOME/albero/config.toml` or `~/.config/albero/config.toml` on
Linux). Top-level keys: `theme` (`default`, `classic`, `moonlit`, `paper`,
`sakura`). `[scene]`: `motion`, `idle_animation` (`always` or `stop`), `idle_fps`,
`leaves`, `insects`, `stars`, `comets`, `lake`, `rising_sun`. `[ui]`: `minimap`,
`minimap_corner` (`top-right`, `top-left`, `bottom-right`, `bottom-left`).

## Requirements

A UTF-8 terminal with ANSI colors (truecolor, 256-color, or 16-color fallback) on
Linux, Windows, or macOS; Rust 1.95 or newer to build; Git CLI for tests. Build
with `cargo build --release`; check with `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings`, and `cargo test`.

## License

Albero is licensed under the GNU General Public License, version 3 only
(`GPL-3.0-only`); see `LICENSE`. `NOTICE` requires preserving the attribution
`Albero. Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>` in copies,
derivative works, and Appropriate Legal Notices.
