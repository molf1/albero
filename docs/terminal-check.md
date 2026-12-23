# Terminal manual check

Automated tests cover the backend chooser, terminal reply parser, fallback
logic, and the headless CPU rasterizer. This checklist is for a real terminal
where Kitty graphics or Sixel can be inspected by eye.

## Build and prepare (Windows)

```powershell
cd F:\albero
cargo build --release
$exe = "F:\albero\target\release\albero.exe"

# Run inside any Git repository, for example:
cd E:\TEMP\opencode\albero-demo-repo
```

Backend behavior:

```powershell
& $exe                  # probes the terminal; Kitty if supported, otherwise native window
& $exe --window         # force the native window
& $exe --kitty          # force Kitty only if the terminal answers the Kitty probe
& $exe --sixel          # the only way to enable Sixel
```

Fallback and clean terminal checks:

```powershell
# Unsupported terminal: should open the native window, leave the prompt usable,
# restore cursor/alt-screen, and not print escape replies or eat typed input.
& $exe
# After closing the window, type a command in the shell; it must appear normally.

# Piped stdin/stdout: no terminal query bytes on stdout, native window opens.
"hello" | & $exe > out.txt 2> err.txt
Get-Item out.txt, err.txt | Select-Object Name, Length   # both 0 bytes

# Redirected stdout only.
& $exe > out.txt 2> err.txt
Get-Item out.txt, err.txt | Select-Object Name, Length   # both 0 bytes
```

CPU rasterizer PNG without a terminal (same options as window screenshots):

```powershell
& $exe --raster "$env:TEMP\albero-start.png"
& $exe --raster "$env:TEMP\albero-x4.png" --zoom 4
& $exe --raster "$env:TEMP\albero-max.png" --zoom max
& $exe --raster "$env:TEMP\albero-focus.png" --zoom max --focus feature/01
```

## Interactive checklist (Kitty / Ghostty / compatible terminal)

- [ ] Launch: run `& $exe` in the repository. Graphics appear inline; the app
      does **not** open a separate native window. If the terminal does not
      answer the Kitty probe, the native window opens instead.
- [ ] Zoom: mouse wheel up/down zooms around the pointer; zoom stops at the
      limits (small trees at 4× initial, max 12× / 1200%). At ≥3× the minimap
      appears in the corner.
- [ ] Pan: drag empty canvas/tree; the view follows the pointer. Dragging over
      the HUD, inspector, or minimap does not pan the canvas.
- [ ] Click: click a commit marker or a commit label; it is highlighted and the
      inspector opens. Click a branch/tag label; its branch commits highlight
      and the rest dim. Double-click a commit to focus it.
- [ ] Minimap: shows the whole tree and the amber viewport frame; click inside
      it to move the camera; it does not cover the status bar.
- [ ] Resize: resize the terminal window. The canvas redraws at the new size,
      the minimap stays in its corner, and the status bar stays visible.
- [ ] Exit: press `q` (or `Ctrl+C`). The cursor, alt screen, mouse modes and raw
      input are restored; the shell prompt accepts typed input normally and no
      probe reply or escape sequence leaks into the shell.

## Sixel

Run `& $exe --sixel` in a Sixel-capable terminal (e.g. xterm with Sixel
enabled, WezTerm, foot, mlterm). Sixel is never selected automatically.
Unsupported terminals must fall back to the native window with the checklist
above.

Force full-frame Sixel updates (no partial dirty rectangles):

```powershell
$env:ALBERO_SIXEL_FULL = "1"
& $exe --sixel
Remove-Item Env:ALBERO_SIXEL_FULL
```

Check glyph edges, larger terminal font sizes, zoom, pan, hover highlight and
the minimap corner; the sequence must stay pixel-aligned without torn strokes.

## WSL check

```powershell
wsl -e sh -lc 'command -v kitty; command -v ghostty'
wsl -e sh -lc 'command -v kitty >/dev/null && kitty --version || echo "kitty not installed"'
```

Do not install anything just for this check; record the result in the report.
