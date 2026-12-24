<div align="center">

```text
                                                                                                                            MOLF1
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        albero                         
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⣰⣆⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        ────────────────────────────
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⣰⣿⣿⡆⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        history   every commit, one tree
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠈⢿⡿⠁⢀⣾⡄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        trunk     the default branch
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⣄⠄⠄⢸⡇⠄⣾⣿⣿⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        limbs     branches and merges
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⣼⣿⣆⠄⢸⡇⢠⣿⣿⠏⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        inspect   commit → file → diff
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠈⢻⣿⣟⠄⢸⣷⡿⠁⠈⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        runs in   Kitty · Sixel · window
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠈⠏⢻⣦⢸⡟⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                        access    read-only · offline
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⢻⣿⡇⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⢹⡇⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⢸⡇⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                                        
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⢸⡇⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⣦⣶⣼⣧⣶⣴⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠉⠉⠉⠉⠉⠉⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                                                              
⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄⠄                                                                       "grown, not drawn"
```

**Git history, grown as a living bonsai.**

`read-only` · `local-first` · `terminal-native`

[site](https://molf1.github.io/albero/) ·
[install](#-install) ·
[usage](#-usage) ·
[gallery](#-gallery) ·
[config](#-config) ·
[build](#-build)

<img src="assets/demo.gif" alt="Albero demo: zoom the tree, inspect a commit and open a diff" width="780">

</div>

> **A mirror, not a linter.** Albero shows your history as it is. The shape of
> the tree is not a score of code quality or of anyone's work. Merges, side
> branches and messy spots are a normal part of real projects. Please don't
> rewrite useful history just to grow a prettier tree, and don't use it to judge
> others.

---

## ┌─ what you get

| | |
|---|---|
| **Living tree** | The default branch is the trunk, branches are limbs, merges arc between parents. |
| **Every commit** | The full local history loads once. Zoom in to reach single commits. |
| **Inspector** | Click a commit for details and changed files, click a file for its diff. |
| **Terminal look** | Black and white by default, thin frames, text in the corners. |
| **Tree only** | Press `F1` to hide everything except the tree and its effects. |
| **Quiet** | Read-only and offline. Albero never writes to Git and never uses the network. |

## ┌─ install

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

## ┌─ usage

Run it inside any Git repository:

```sh
albero              # picks Kitty graphics if available, otherwise a window
albero --window     # native window
albero --sixel      # Sixel terminals, e.g. Windows Terminal
```

| Control | Action |
|---|---|
| drag | pan |
| wheel | zoom |
| click commit | open the inspector |
| click file | show its diff |
| `F1` | tree only, on and off |
| `q` | quit (terminal mode) |
| drag top bar | move the window |
| double-click top bar | maximize the window |

<details>
<summary><b>All flags</b></summary>

<br>

| Flag / command | Meaning |
|---|---|
| `--window` | force the native window |
| `--kitty` | use Kitty graphics |
| `--sixel` | use Sixel |
| `--config <path>` | use this config file |
| `--screenshot <png>` | save a native-window screenshot and exit |
| `--raster <png>` | render a 1280×800 frame without a terminal or window |
| `--zoom <factor\|max>` | zoom for `--screenshot` and `--raster` |
| `--focus <branch>` | center `--screenshot` or `--raster` on a branch |
| `--debug-positions` | draw debug commit markers |
| `register [--quiet\|-q]` | register desktop integration and uninstaller |
| `uninstall [--quiet\|-q]` | remove Albero from this computer |
| `--version`, `-V` | print the version |
| `--help`, `-h` | print help |

`--config`, `--screenshot`, `--raster`, `--zoom` and `--focus` also accept the
`--flag=value` form. `ALBERO_SIXEL_FULL=1` sends every Sixel frame in full.

</details>

## ┌─ gallery

One layout for every repository: from 69 commits to 20,000.

| start view | max zoom |
|:---:|:---:|
| <img src="assets/showcase/01-small-default.png" width="400" alt="Small repository, start view"> | <img src="assets/showcase/03-small-max-default.png" width="400" alt="Small repository, max zoom"> |
| <sub>69 commits · 20 branches</sub> | <sub>single commits</sub> |
| <img src="assets/showcase/05-large-default.png" width="400" alt="Large repository, start view"> | <img src="assets/showcase/07-large-max-default.png" width="400" alt="Large repository, max zoom"> |
| <sub>20,000 commits · 24 branches</sub> | <sub>single commits</sub> |

<details>
<summary><b>Themes</b></summary>

<br>

| default | moonlit |
|:---:|:---:|
| <img src="assets/themes/default.png" width="400" alt="default theme"> | <img src="assets/themes/moonlit.png" width="400" alt="moonlit theme"> |
| **paper** | **sakura** |
| <img src="assets/themes/paper.png" width="400" alt="paper theme"> | <img src="assets/themes/sakura.png" width="400" alt="sakura theme"> |

</details>

## ┌─ config

Put `albero.toml` in your repository, or pass `--config <path>`. Every key is
optional. Most changes apply while Albero is running; `[window] width`/`height`
and `[tree] shape_seed` require a restart, and a config file that did not exist
at startup is not watched.

```toml
theme = "default"   # default | classic | moonlit | paper | sakura

[scene]
idle_animation = "always"   # or "stop"
idle_fps = 12
leaves = true
insects = true

[ui]
minimap = true
minimap_corner = "top-right"
```

The default theme is black and white. Set `theme = "classic"` for the colourful
look. All keys are described in [`albero.toml`](albero.toml).

Lookup order: `--config`, `ALBERO_CONFIG`, `./albero.toml` or `./.albero.toml`,
then the global file (`%APPDATA%\albero\config.toml` on Windows, or
`$XDG_CONFIG_HOME/albero/config.toml` / `~/.config/albero/config.toml` on Linux).

## ┌─ build

Needs Rust 1.95+ and Kitty or an OpenGL desktop. Tests also need the Git CLI.

```sh
cargo build --release
cargo test
```

The workspace has two crates: `albero-core` (Git, history, layout) and `albero`
(the app). Performance notes are in [`docs/perf.md`](docs/perf.md), terminal
checks in [`docs/terminal-check.md`](docs/terminal-check.md).

---

<div align="center">
<sub>Early development · SHA-1 repositories only · read-only by design</sub>
</div>
