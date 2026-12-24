<div align="center">

<img src="assets/icon.png" alt="Albero bonsai icon" width="72">

# Albero

**Git history, grown as a living bonsai.**

<sub>Read-only · local-first · terminal-native</sub>

<br>

<a href="https://molf1.github.io/albero/"><b>albero site ↗</b></a>
&nbsp;·&nbsp;
<a href="#demo">Demo</a>
&nbsp;·&nbsp;
<a href="#showcase">Showcase</a>
&nbsp;·&nbsp;
<a href="#themes">Themes</a>
&nbsp;·&nbsp;
<a href="#customize">Customize</a>
&nbsp;·&nbsp;
<a href="#install">Install</a>
&nbsp;·&nbsp;
<a href="#features">Features</a>
&nbsp;·&nbsp;
<a href="#build">Build</a>

## Install

Linux

```sh
curl -fsSL https://molf1.github.io/albero/install.sh | sh
```

The install script uses the system package manager when available (`apt`, `dnf`, `yum`, `zypper`, `pacman`, or `apk`) and falls back to a user-local install with `albero uninstall`.

Package managers

```sh
# Debian / Ubuntu
curl -fL -o albero.deb https://github.com/molf1/albero/releases/latest/download/albero_amd64.deb
sudo apt install ./albero.deb
sudo apt remove albero

# Fedora / RHEL / openSUSE
curl -fL -o albero.rpm https://github.com/molf1/albero/releases/latest/download/albero_x86_64.rpm
sudo dnf install ./albero.rpm
sudo dnf remove albero

# Arch Linux
curl -fL -o albero.pkg.tar.zst https://github.com/molf1/albero/releases/latest/download/albero_x86_64.pkg.tar.zst
sudo pacman -U ./albero.pkg.tar.zst
sudo pacman -R albero

# Alpine Linux
wget -qO /tmp/albero.apk https://github.com/molf1/albero/releases/latest/download/albero_x86_64.apk
sudo apk add --allow-untrusted --force-non-repository /tmp/albero.apk
sudo apk del albero
```

For `arm64` use the `albero_arm64.deb`, `albero_aarch64.rpm`, or `albero_aarch64.pkg.tar.zst` assets. Release files use versionless names and are covered by one `sha256.sum`.

Windows

```powershell
irm https://molf1.github.io/albero/install.ps1 | iex
```

<sub>Installs the latest release, registers Albero in the system and adds a clean uninstaller.<br>
Remove anytime with your package manager or <code>albero uninstall</code> (Windows also lists Albero in Settings → Apps).<br>
Prebuilt binaries: Linux x86_64 (glibc + musl/Alpine) / arm64 · Windows x86_64. macOS builds are coming soon.</sub>

<img src="assets/cover.png" alt="Albero — a single terminal-glyph bonsai centered on black" width="820">

<sub>◆</sub>

</div>

---

<div align="center">

## Demo

<img src="assets/demo.gif" alt="Albero demo: inspect a commit, open a diff, zoom the tree and pan the canvas" width="780">

<sub>Click a commit to inspect it, open a changed file for its diff, wheel-zoom into the foliage, then drag the canvas.</sub>

## Showcase

One universal layout pipeline — no per-repository presets. The same rules grow a 68-commit repository and a 20,000-commit tree; sparse or very large crowns receive procedural bonsai boughs scaled to height. Shown in the `classic` colour palette (the previous default, enabled with `theme = "classic"`) and the light `paper` theme, at the start view and at max zoom.

<table align="center">
<tr>
<td align="center"><a href="assets/showcase/01-small-default.png"><img src="assets/showcase/01-small-default.png" width="170" alt="Small repository, default theme"></a><br><b>small · default</b><br><sub>68 commits · 21 branches · start</sub></td>
<td align="center"><a href="assets/showcase/02-small-paper.png"><img src="assets/showcase/02-small-paper.png" width="170" alt="Small repository, paper theme"></a><br><b>small · paper</b><br><sub>68 commits · 21 branches · start</sub></td>
<td align="center"><a href="assets/showcase/03-small-max-default.png"><img src="assets/showcase/03-small-max-default.png" width="170" alt="Small repository at max zoom, default theme"></a><br><b>small · max zoom</b><br><sub>default theme · drawn markers</sub></td>
<td align="center"><a href="assets/showcase/04-small-max-paper.png"><img src="assets/showcase/04-small-max-paper.png" width="170" alt="Small repository at max zoom, paper theme"></a><br><b>small · max zoom</b><br><sub>paper theme · drawn markers</sub></td>
</tr>
<tr>
<td align="center"><a href="assets/showcase/05-large-default.png"><img src="assets/showcase/05-large-default.png" width="170" alt="Large repository, default theme"></a><br><b>large · default</b><br><sub>20,000 commits · 24 branches · start</sub></td>
<td align="center"><a href="assets/showcase/06-large-paper.png"><img src="assets/showcase/06-large-paper.png" width="170" alt="Large repository, paper theme"></a><br><b>large · paper</b><br><sub>20,000 commits · 24 branches · start</sub></td>
<td align="center"><a href="assets/showcase/07-large-max-default.png"><img src="assets/showcase/07-large-max-default.png" width="170" alt="Large repository at max zoom, default theme"></a><br><b>large · max zoom</b><br><sub>default theme · drawn markers</sub></td>
<td align="center"><a href="assets/showcase/08-large-max-paper.png"><img src="assets/showcase/08-large-max-paper.png" width="170" alt="Large repository at max zoom, paper theme"></a><br><b>large · max zoom</b><br><sub>paper theme · drawn markers</sub></td>
</tr>
</table>

## Features

**Living Git tree**<br>
<sub>Real DAG layout: the default branch is always the trunk, branches grow as limbs, merges arc between parents, and refs sit on the commits they actually point to.</sub>

<br>

**Universal scale**<br>
<sub>Tiny seeds stay small; giant repositories compact to a readable skeleton while the crown widens and grows with tree height and commit age.</sub>

<br>

**Terminal-glyph art**<br>
<sub>Monochrome glyphs in the default theme — an age gradient, sparse falling leaves, tiny insects and shape-led HEAD, selection and hover cues; coloured themes and the classic default add branch tints and a warm amber HEAD.</sub>

<br>

**Inspection on demand**<br>
<sub>Click a commit for metadata, parents and changed files; click a file for its unified diff. The inspector glides between docks as you pan.</sub>

<br>

**Quiet and local**<br>
<sub>Read-only, offline, SHA-1 repositories only. Full local history loads once; zooming never reloads the tree.</sub>

<br>

**Terminal-first**<br>
<sub>Detects Kitty graphics by querying the terminal, paints zlib-compressed partial updates with synchronized output, skips unchanged frames, and falls back cleanly to the native window. Sixel is opt-in with <code>--sixel</code>.</sub>

<br>

**Live configuration**<br>
<sub>TOML config with <code>toml</code> + <code>serde</code>, watched with <code>notify</code>: valid edits apply live in Kitty, Sixel and the native window; broken files keep the last good config and show a line-numbered banner. Themes, scene effects, minimap corner, branch tint strength and commit size/brightness are all configurable.</sub>

<br>

**Alive at rest, smooth in motion**<br>
<sub>Falling leaves, insects and theme effects keep moving at a configurable idle rate (12 fps by default) while zoom, pan and hover run up to 60 fps. An <code>idle_animation = "stop"</code> option pauses background effects after inactivity; terminal focus reporting and native window focus loss pause work while unfocused.</sub>

## Themes

The default theme is a black-and-white terminal look: black ground, white and grey glyphs, no colour in branches, labels, HEAD, commits, the sun or effects. HEAD, selection, hover and errors are distinguished by shape, brightness and inversion instead. Other built-in themes stay coloured. Switch with one line in <a href="albero.toml"><code>albero.toml</code></a>; set <code>theme = "classic"</code> to restore the previous colourful default palette (amber HEAD, green foliage, wood tones).

<table align="center">
<tr>
<td align="center"><a href="assets/themes/default.png"><img src="assets/themes/default.png" width="360" alt="Albero classic colour theme"></a><br><b>default / classic</b><br><sub>monochrome terminal UI · classic restores the amber-HEAD colour palette</sub></td>
<td align="center"><a href="assets/themes/moonlit.png"><img src="assets/themes/moonlit.png" width="360" alt="Albero moonlit theme"></a><br><b>moonlit</b><br><sub>night sky · silver-blue foliage · animated stars + comets</sub></td>
</tr>
<tr>
<td align="center"><a href="assets/themes/paper.png"><img src="assets/themes/paper.png" width="360" alt="Albero paper theme"></a><br><b>paper</b><br><sub>light ivory · ink wood · red sun rising above the tree</sub></td>
<td align="center"><a href="assets/themes/sakura.png"><img src="assets/themes/sakura.png" width="360" alt="Albero sakura theme"></a><br><b>sakura</b><br><sub>plum night · blossom foliage · lakeside with falling leaves</sub></td>
</tr>
</table>

## Customize

Every colour, tree palette and scene toggle lives in a plain, commented config file — see <a href="albero.toml"><code>albero.toml</code></a> for the full reference with commented themes and a custom light palette. Copy it into any repository, or pass <code>--config path</code>.

<sub>
Load order: <code>--config &lt;path&gt;</code> → <code>ALBERO_CONFIG</code> → <code>./albero.toml</code> → global config.<br>
Syntax: TOML (<code>toml</code> + <code>serde</code>), <code># comments</code>, sections <code>[window]</code>, <code>[tree]</code>, <code>[scene]</code>, <code>[ui]</code>.<br>
Colours: quoted hex <code>"#rrggbb"</code> or <code>"#rgb"</code>. Every key is optional. The file is watched with <code>notify</code>: valid edits reload live (also in Kitty/Sixel); a broken file keeps the last good config and shows a line-numbered error banner.
</sub>

<br>

`theme = "chosen-theme"`<br>
<sub>
Built-in themes: <b>default</b> (black-and-white terminal UI) · <b>classic</b> (previous colourful default) · <b>moonlit</b> (night sky) · <b>paper</b> (light ivory) · <b>sakura</b> (plum blossom). Set <code>theme = "classic"</code> to restore the old coloured default look; colours can also be re-enabled with custom <code>[window]</code>/<code>[tree]</code> hex values and <code>branch_tints = true</code>.
</sub>

<br>

<sub>
Change window size with <code>[window] width / height</code> (320–7680 px).<br>
Changing only <code>[window] background</code> to a light colour automatically switches unspecified colours to a readable light baseline.<br>
Tune the tree with <code>[tree] wood_dark / wood_light / leaf_dark / leaf_light / ground</code>, <code>shape_seed</code> to reshape it, <code>branch_tints</code>, <code>branch_tint_strength</code> (0–2), and <code>commit_size</code> (0.5–2) / <code>commit_brightness</code> (0.2–2).<br>
Scene toggles: <code>stars</code>, <code>comets</code>, <code>lake</code>, <code>rising_sun</code>, <code>leaves</code>, <code>insects</code>, <code>motion</code>.<br>
Animation: <code>idle_animation = "always" | "stop"</code> (default <code>always</code>), <code>idle_fps</code> (default <code>12</code>, 1-60) and <code>interaction_fps</code> (default <code>60</code>, 1-60); unchanged frames are not sent. With <code>stop</code>, background effects pause after 2 s without input.<br>
Overlay: <code>[ui] minimap = true</code> and <code>minimap_corner = "top-right" | "top-left" | "bottom-right" | "bottom-left"</code> (falls back to a free corner if the inspector/status bar overlaps).<br>
<b>moonlit</b> enables stars + comets · <b>paper</b> enables the red sun that rises slowly and stays above the tree · <b>sakura</b> enables the lakeside shore with falling leaves. The theme previews above show the colourful classic look; <b>default</b> is monochrome.<br>
Config mistakes show a clear line-numbered banner; idle CPU/bytes measurements are in <a href="docs/perf.md"><code>docs/perf.md</code></a>.
</sub>

## Specs

<sub>
Scale: 5 → 20,000+ commits &nbsp;·&nbsp; History: full local walk<br>
Display skeleton: up to ~12 chains / ~170 nodes &nbsp;·&nbsp; Git: local, SHA-1, read-only, offline<br>
Rendering: terminal glyphs · Kitty graphics (probed, zlib, partial rectangles, cached idle static layer, <code>?2026</code>, focus reporting pause) · Sixel with <code>--sixel</code> · native OpenGL window (cached idle static texture, focus pause) · start frame fits roots and rising sun<br>
Workspace: <code>albero-core</code> (git, history, layout, scale; no egui) + <code>albero</code> app<br>
Config: TOML with hot reload, four themes, scene effects, minimap, branch tints, commit markers and animation controls<br>
Stack: Rust 1.95+ · eframe/egui · gix · flate2 (zlib-rs) · toml · serde · notify · png
</sub>

## Controls

<sub>
<b>Drag</b> pan &nbsp;·&nbsp; <b>Wheel</b> zoom &nbsp;·&nbsp; <b>Click commit</b> inspect &nbsp;·&nbsp; <b>Click file</b> diff<br>
<b>F1</b> toggle tree only &nbsp;·&nbsp; <b>Drag top bar</b> move window &nbsp;·&nbsp; <b>Double-click top bar</b> maximize<br>
Tree-only mode hides the HUD, zoom readout, banners, minimap, inspector, window buttons, all labels, HEAD and commit markers; the tree, roots, leaves and effects stay. Hidden controls ignore the mouse. Works in the native window and in Kitty and Sixel (both F1 escape sequences).
</sub>

## Build

`cargo build --release`<br>
`./target/release/albero`<br>
`./target/release/albero --window`

<br>

<sub>
Run inside any Git repository. Flags: <code>--window</code> · <code>--sixel</code> · <code>--kitty</code> · <code>--config &lt;path&gt;</code> · <code>--zoom &lt;factor|max&gt;</code> · <code>--focus &lt;branch&gt;</code> · <code>--screenshot &lt;png&gt;</code> · <code>--raster &lt;png&gt;</code>.<br>
Terminal backend is chosen by querying the terminal (Kitty <code>a=q</code> + DA1, max 200 ms), not by terminal name; unsupported terminals, pipes and redirected output fall back to the native window cleanly. Sixel is enabled only by <code>--sixel</code>.<br>
<code>--raster &lt;png&gt;</code> saves a 1280×800 CPU-rasterizer frame with no terminal or window (use <code>--zoom</code>/<code>--focus</code> as with screenshots).<br>
Set <code>ALBERO_SIXEL_FULL=1</code> to send every Sixel frame as a full opaque frame (no partial updates).<br>
Kitty output uses zlib compression, one reused image id with partial root-frame updates, and synchronized output (<code>?2026</code>); unchanged frames are skipped, idle ambient animation defaults to 12 fps with cached static layer and partial particle rectangles, interaction stays up to 60 fps, and focus reporting pauses idle work when the terminal loses focus.<br>
Verified manually in Kitty 0.41.1 (Debian 13 VM) using <code>docs/terminal-check.md</code>, plus the Windows 11 native window, pipes/redirection, and the CPU rasterizer PNG. Ghostty was not installed in the test environment.<br>
Tests: <code>cargo test</code> · <code>cargo fmt --check</code>.<br>
Needs Rust 1.95+, Git CLI for tests, and Kitty or an OpenGL desktop.
</sub>

<br><br>

<sub>Early development · read-only by design — Albero never writes to Git state and never touches the network.</sub>

</div>
