# Terminal manual check

Automated tests cover loading, rendering, input mapping, inspector/diff,
minimap, animations, and `--dump`. This checklist is for real terminals where
colors, sizing, resize, and terminal restoration should be checked by eye.

## Build and smoke check

```sh
cargo build --release
./target/release/albero --dump 120x40
./target/release/albero --dump 120x40 --zoom max
./target/release/albero --dump 120x40 --focus main
```

`--dump` should print the HUD with the repository name and branch, the tree,
and the bottom zoom/F1 status line, then exit. Outside a Git repository it
should exit non-zero with `not a git repository` and no panic. Test all themes
with a temporary config or `--config`:

```toml
theme = "default"   # also classic, moonlit, paper, sakura
```

- `moonlit` shows stars and occasional comets.
- `paper` shows the light palette and rising sun.
- `sakura` shows the lake and shoreline glints.
- `default` and `classic` show mist, leaves, insects, and sway.

## Matrix

Check at least:

- kitty, foot or Alacritty, GNOME Terminal, Windows Terminal, conhost
- macOS Terminal.app (if available)
- tmux and SSH
- `TERM=xterm` (16 colors), `TERM=xterm-256color`, and truecolor
- 80x24, 120x40, and resizing while running

## Interactive checklist

- [ ] Launch inside a Git repository with no arguments; the tree appears and
  the alternate screen is used.
- [ ] HUD shows `repo:branch@short-hash`, the zoom percentage, and `[F1]`; no
  text overlaps at 80x24.
- [ ] Pan with arrows/`hjkl` and mouse drag; zoom with `+`/`-` and wheel.
  `R` resets the view; `Home` resets when the canvas is focused.
- [ ] `n`/`p` select previous/next commit. `Enter` or clicking a commit opens
  the inspector; clicking empty canvas closes it and clears selection.
- [ ] Keyboard-only inspector: `Enter`, arrow/j or PageDown to pick a file,
  `Enter` to focus diff, scroll diff with arrows/PageUp/PageDown/End/`hl`,
  `Esc` back to files, `Esc` closes. Merge commits list parents; choose with
  `1`-`9`, clicks, or left/right in the file panel.
- [ ] Diff shows gutter, colors, binary/oversized messages, and retry on error
  with `R` or clicking the error row.
- [ ] Tab cycles focus between canvas, commit/files, and diff; wheel scrolls
  the panel under the cursor.
- [ ] At 3x initial zoom the minimap appears in the configured corner
  (`top-right`, `top-left`, `bottom-right`, `bottom-left`); clicking inside it
  moves the camera. It avoids the HUD and inspector.
- [ ] `F1`/`t` hides HUD, labels, inspector, and minimap and keeps the tree and
  effects; press again to restore.
- [ ] Animations use wall time, not frame count. `motion = false` freezes
  effects; `idle_animation = "stop"` stops idle redraws after 2 s.
- [ ] Resize the terminal; layout reflows without panic and the status line
  stays visible.
- [ ] Resize to a tiny window (for example 20x5); no panic.
- [ ] Exit with `q` or `Ctrl+C`. The shell prompt returns normally, cursor and
  alternate screen are restored, and mouse/focus reporting modes are disabled.

## Cleanup check

After quitting, run `stty -a` or type a command in the same shell; input and
echo should behave normally with no leftover escape sequences.
