<div align="center">

<img src="assets/icon.png" alt="Albero bonsai icon" width="72">

# Albero

**Git history, grown as a living bonsai.**

<sub>Read-only · local-first · terminal-native</sub>

<br>

<!-- website placeholder: replace this URL with the live site -->
<a href="https://albero.example"><b>albero.example ↗</b></a>
&nbsp;·&nbsp;
<a href="#demo">Demo</a>
&nbsp;·&nbsp;
<a href="#showcase">Showcase</a>
&nbsp;·&nbsp;
<a href="#features">Features</a>
&nbsp;·&nbsp;
<a href="#build">Build</a>

<img src="assets/cover.png" alt="Albero — a single terminal-glyph bonsai centered on black" width="820">

<sub>◆</sub>

*“Simplicity is the ultimate sophistication.”*

<sub>— attributed to Leonardo da Vinci</sub>

</div>

---

<div align="center">

## Demo

<img src="assets/demo.gif" alt="Albero demo: inspect a commit, open a diff, zoom the tree and pan the canvas" width="780">

<sub>Click a commit to inspect it, open a changed file for its diff, wheel-zoom into the foliage, then drag the canvas.</sub>

## Showcase

One universal layout pipeline — no per-repository presets. The same rules grow a five-commit seedling and a 20,000-commit tree; sparse or very large crowns receive procedural bonsai boughs scaled to height.

<table align="center">
<tr>
<td align="center"><a href="assets/showcase/01-tiny.png"><img src="assets/showcase/01-tiny.png" width="150" alt="01-tiny"></a><br><b>01-tiny</b><br><sub>5 commits<br>2 branches</sub></td>
<td align="center"><a href="assets/showcase/02-small.png"><img src="assets/showcase/02-small.png" width="150" alt="02-small"></a><br><b>02-small</b><br><sub>45 commits<br>5 branches</sub></td>
<td align="center"><a href="assets/showcase/03-medium.png"><img src="assets/showcase/03-medium.png" width="150" alt="03-medium"></a><br><b>03-medium</b><br><sub>320 commits<br>10 branches</sub></td>
<td align="center"><a href="assets/showcase/04-large.png"><img src="assets/showcase/04-large.png" width="150" alt="04-large"></a><br><b>04-large</b><br><sub>2,400 commits<br>23 branches</sub></td>
<td align="center"><a href="assets/showcase/05-gigantic.png"><img src="assets/showcase/05-gigantic.png" width="150" alt="05-gigantic"></a><br><b>05-gigantic</b><br><sub>20,000 commits<br>56 branches</sub></td>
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
<sub>Monochrome glyphs, an age gradient, subtle branch tints, sparse falling leaves, tiny insects, and a single warm amber light for HEAD.</sub>

<br>

**Inspection on demand**<br>
<sub>Click a commit for metadata, parents and changed files; click a file for its unified diff. The inspector glides between docks as you pan.</sub>

<br>

**Quiet and local**<br>
<sub>Read-only, offline, SHA-1 repositories only. History loads in 100-commit pages with explicit <b>Load more</b>; zooming never reloads the tree.</sub>

## Specs

<sub>
Scale: 5 → 20,000+ commits &nbsp;·&nbsp; History: 100 commits per page<br>
Display skeleton: up to ~12 chains / ~170 nodes &nbsp;·&nbsp; Git: local, SHA-1, read-only, offline<br>
Rendering: terminal glyphs · Kitty graphics / Sixel / OpenGL window fallback<br>
Stack: Rust 1.95+ · eframe/glow · gix
</sub>

## Controls

<sub>
<b>Drag</b> pan &nbsp;·&nbsp; <b>Wheel</b> zoom &nbsp;·&nbsp; <b>Click commit</b> inspect &nbsp;·&nbsp; <b>Click file</b> diff<br>
<b>Drag top bar</b> move window &nbsp;·&nbsp; <b>Double-click top bar</b> maximize
</sub>

## Build

`cargo build --release`<br>
`./target/release/albero`<br>
`./target/release/albero --window`

<br>

<sub>
Run inside any Git repository. Flags: <code>--window</code> · <code>--sixel</code> · <code>--kitty</code>.<br>
Tests: <code>cargo test</code> · <code>cargo fmt --check</code>.<br>
Needs Rust 1.95+, Git CLI for tests, and Windows Terminal 1.22+ / Kitty / an OpenGL desktop.
</sub>

<br><br>

<sub>Early development · read-only by design — Albero never writes to Git state and never touches the network.</sub>

</div>
