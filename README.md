# Albero

Git history, grown as a living bonsai.

Albero is a read-only, offline terminal UI for Git history. The default branch is
the trunk, branches are limbs, merges arc between parents, and every commit is a
node you can inspect. It renders with terminal cells and colors, so it works over
SSH, in tmux, and in any modern terminal.

> **A mirror, not a linter.** Albero shows your history as it is. The shape of
> the tree is not a score of code quality or of anyone's work. Merges, side
> branches and messy spots are a normal part of real projects. Please do not
> rewrite useful history just to grow a prettier tree, and do not use it to judge
> others.

## What you get

- **Living tree** — default branch trunk, branch limbs, merge arcs, roots, and a
  glyph canopy that sways gently.
- **Every commit** — full local history loads once; zoom in to inspect individual
  commits, hashes, and subjects.
- **Inspector and diff** — commit details, merge parent selection, changed files,
  and a syntax-colored diff with a line-number gutter.
- **Keyboard and mouse** — pan, zoom, select commits, open the inspector, switch
  panels, scroll diffs, and click the minimap. Everything works without a mouse.
- **Themes and effects** — `default`, `classic`, `moonlit`, `paper`, and `sakura`,
  with optional stars, comets, lake, rising sun, falling leaves, and insects.
- **Quiet** — read-only and offline. Albero never writes to Git and never uses the
  network. No graphics stack or special terminal features are required.

## Install

**Linux**

```sh
curl -fsSL https://molf1.github.io/albero/install.sh | sh
```

**Windows**

```powershell
irm https://molf1.github.io/albero/install.ps1 | iex
```

<details>
<summary><b>Manual packages</b> (deb, rpm, pacman, apk)</summary>

<br>

```sh
# Debian / Ubuntu
curl -fLO https://github.com/molf1/albero/releases/latest/download/albero_amd64.deb
sudo apt install ./albero_amd64.deb

# Fedora / RHEL
curl -fLO https://github.com/molf1/albero/releases/latest/download/albero_x86_64.rpm
sudo dnf install ./albero_x86_64.rpm

# openSUSE
curl -fLO https://github.com/molf1/albero/releases/latest/download/albero_x86_64.rpm
sudo zypper --non-interactive --no-gpg-checks install ./albero_x86_64.rpm

# Arch Linux
curl -fLO https://github.com/molf1/albero/releases/latest/download/albero_x86_64.pkg.tar.zst
sudo pacman -U ./albero_x86_64.pkg.tar.zst

# Alpine Linux
wget https://github.com/molf1/albero/releases/latest/download/albero_x86_64.apk
sudo apk add --allow-untrusted --force-non-repository ./albero_x86_64.apk
```

For arm64 use `albero_arm64.deb`, `albero_aarch64.rpm` or
`albero_aarch64.pkg.tar.zst`. Checksums are in `sha256.sum` on the release page.

</details>

Prebuilt: Linux x86_64 (glibc, musl) and arm64, Windows x86_64.

The Linux installer detects apt, dnf, yum, pacman, apk, and zypper systems, x86_64,
aarch64, and armv7 CPUs, and glibc or musl; it prefers the static musl binary
when available and falls back to glibc. It installs to `/usr/local/bin` as root
or `~/.local/bin` otherwise and creates a desktop entry with `Terminal=true`.
The Windows installer detects x64, x86, and arm64, installs to
`%ProgramFiles%\Albero`, adds it to `PATH`, creates a Start Menu shortcut, and
registers an Uninstall entry for Settings -> Apps.

To uninstall a Linux script install, run `sh scripts/uninstall.sh` from a
checkout or `albero uninstall`; packages installed with a distro package manager
(`.deb`, `.rpm`, pacman, or apk) should be removed with that package manager. On
Windows use Settings -> Apps or `albero uninstall`.

`albero register` installs desktop integration: a `.desktop` launcher on Linux
with `Terminal=true`, or a Start Menu shortcut on Windows, plus an uninstaller.
`albero uninstall` removes the binary, integration files, and registrations.

## Usage

Run inside any Git repository:

```sh
albero
albero --config ./albero.toml
albero --dump 120x40
albero --dump 120x40 --zoom max
albero --dump 120x40 --focus feature/01
```

### Controls

| Key | Action |
|---|---|
| arrows / `hjkl` | pan canvas; navigate/scroll the focused panel |
| `+` / `-` | zoom in / out |
| `R` | reset view (or retry an error) |
| `Home` / `End` | scroll the focused panel to top / bottom; `Home` resets the view on canvas |
| `PageUp` / `PageDown` | scroll the focused panel by a page |
| `n` / `p` | next / previous commit |
| `1`–`9` | choose a parent to compare on a merge commit |
| `Enter` | open the inspector; select a file / focus the diff |
| `Tab` | switch panel focus |
| `Esc` | go back one level (diff → files → close); deselect when closed |
| `F1` / `t` | tree only, on and off |
| `q` / `Ctrl+C` | quit |

| Mouse | Action |
|---|---|
| drag | pan the canvas |
| wheel | zoom under the cursor; scroll the panel under the cursor |
| click commit | open the inspector |
| click file or parent row | select it |
| click diff error row | retry the request |
| click minimap | move the camera |

In the inspector, `Tab` cycles focus between canvas, commit/files, and diff. The
focused commit panel scrolls with arrows/`jk`, `PageUp`/`PageDown`, and `End`;
the focused diff scrolls vertically and horizontally with arrows/`hl`.

### Flags

| Flag / command | Meaning |
|---|---|
| `--config <path>` | use this config file |
| `--dump <COLSxROWS>` | print one frame as plain text and exit |
| `--zoom <factor\|max>` | initial zoom (or zoom for `--dump`) |
| `--focus <branch>` | center the initial view or dump on a branch |
| `register [--quiet\|-q]` | register desktop integration and uninstaller |
| `uninstall [--quiet\|-q]` | remove Albero from this computer |
| `--version`, `-V` | print the version |
| `--help`, `-h` | print help |

`--config=value`, `--dump=value`, `--zoom=value`, and `--focus=value` are also
accepted.

## Config

Put `albero.toml` in your repository, or pass `--config <path>`. Every key is
optional. Most changes apply while Albero is running; config keys are documented
in [`albero.toml`](albero.toml).

```toml
theme = "default"   # default | classic | moonlit | paper | sakura

[scene]
motion = true
idle_animation = "always"   # or "stop"
idle_fps = 12
leaves = true
insects = true
stars = false
comets = false
lake = false
rising_sun = false

[ui]
minimap = true
minimap_corner = "top-right"   # top-right | top-left | bottom-right | bottom-left
```

The default theme is black and white. `classic` is the colourful palette,
`moonlit` adds stars and comets, `paper` is a light theme with a rising sun, and
`sakura` adds a lake beside the tree. The minimap appears at 3× initial zoom and
clicking it moves the camera.

Lookup order: `--config`, `ALBERO_CONFIG`, `./albero.toml` or `./.albero.toml`,
then the global file (`%APPDATA%\albero\config.toml` on Windows, or
`$XDG_CONFIG_HOME/albero/config.toml` / `~/.config/albero/config.toml` on Linux).

## Requirements

- Runtime: a UTF-8 terminal with ANSI colors (truecolor, 256-color, or 16-color
  fallback), Linux, Windows, or macOS. No graphics stack or bundled font is
  required.
- Build: Rust 1.95 or newer.
- Tests: the Git CLI is required for history and repository tests.

The workspace has two crates: `albero-core` (Git, history, layout) and `albero`
(the terminal app).

## Build and test

```sh
cargo build --release
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Performance measurements are in [`docs/perf.md`](docs/perf.md). Manual terminal
checks are in [`docs/terminal-check.md`](docs/terminal-check.md).

## License

Albero is licensed under the GNU General Public License, version 3 only
(`GPL-3.0-only`). See [`LICENSE`](LICENSE) for the full text.

Additional condition under GPL-3.0 section 7(b): preserve the attribution
`Albero. Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>` in copies,
derivative works, and Appropriate Legal Notices; see [`NOTICE`](NOTICE).

---

SHA-1 repositories only · read-only by design
