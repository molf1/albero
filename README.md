<div align="center">

# Albero

**Git history, grown as a living bonsai.**

<img src="assets/cover.png" alt="Albero — a Git history rendered as a terminal-glyph bonsai" width="560">

<sub>Read-only · local-first · terminal-native</sub>

</div>

Albero turns a Git repository's commit graph into an animated bonsai drawn with
terminal glyphs. Branches grow as independent limbs, commits become nodes,
merges arc between parents, and refs sit on the tips they actually point to.
The result is a history you can read like a tree — and inspect like a repository.

## Features

**Living Git tree**
- Real DAG layout: first-parent chains form trunk and limbs, with each local branch growing its own limb and commits.
- Merges drawn as curved edges; branch labels attached to the commit each ref actually points to.
- Collision-free commit placement in an unbounded world — large histories expand naturally instead of collapsing into a fixed silhouette.
- Long histories become long limbs; short branches stay short. Tiny seed repositories still look like small trees.

**Terminal-glyph art**
- Monochrome base with an age gradient: older commits and lower trunk dimmer, fresh tips brighter.
- Warm amber accent and a soft glow for `HEAD` and the newest nodes.
- Subtle per-branch leaf tints so branches read without labels.
- Data-driven foliage: denser, brighter pads where a branch holds more commits; sparser and dimmer on old branches.
- Sparse falling leaf glyphs, tiny cross-shaped insects, gentle foliage sway and shimmer.
- Roots, exposed trunk flare and a soft horizon line with mist and a faint reflection.

**Zoom & readability**
- Far zoom shows only clean commit diamonds: hollow diamonds for regular commits, filled double-contour diamonds for merges.
- Medium and close zoom reveal fuller glyph detail while canopy volume and silhouette stay constant.
- Smooth subpixel glyph placement and clipped-free edges at every zoom level.
- Hovering and selection animate markers without hiding the history.

**Inspection**
- Select a commit to open a docked inspector with commit metadata, message, parents and changed files.
- Selecting a file reveals a unified diff in its own lower pane; the pane expands smoothly and only as far as the code needs.
- The inspector glides between left and right docks as you pan the canvas, and closes only on a canvas click.
- Collapsible commit details, parent comparison for merges, diff coloring, binary/oversized/submodule notices.

**Motion & feel**
- Weighty camera inertia, smooth wheel zoom and eased focus.
- Tree grow-in reveal, animated HUD, banners, status panel and inspector open/close transitions.
- Ambient life keeps running without mouse movement; motion respects reduced-motion settings.

**Terminal-native**
- Inline rendering in Windows Terminal and Kitty using Kitty graphics or Sixel, auto-detected and preferred in that order.
- Borderless fallback window with a custom top bar when no inline terminal is available.
- Paginated history that pages forward as you explore large repositories.

**Quiet by design**
- Read-only and local: Albero reads your repository only, with no network access and no commands that mutate Git state.
- SHA-1 repositories only.
- Deterministic rendering for the same repository and history.

## Requirements

- Stable Rust 1.95 or newer to build from source
- Git CLI on `PATH` for tests
- Windows Terminal 1.22+ (Sixel), Kitty, or an OpenGL-capable desktop for the window fallback
- On Windows with the GNU toolchain: GNU binutils (`as`, `dlltool`) on `PATH`

## Releases

Release packaging is planned through **cargo-dist**. Prebuilt archives and
future install instructions will live in this section once the release
pipeline is enabled.

## Status

Early development. Albero is a read-only local Git history viewer; branch
operations, write actions, formatted patches and remote synchronization are
intentionally out of scope.
