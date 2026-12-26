text
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣰⣆       ┌─ albero ──────────────────────────────────┐
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣰⣿⣿⡆     │                                          │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⢿⡿⠁     │  A read-only, offline terminal UI for Git │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣄⠀⠀⢸⡇       │  history.                                 │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣼⣿⣆⠀⢸⡇       │                                          │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⢻⣿⣟⠀⢸⣷       │  The default branch is the trunk.        │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠈⠏⢻⣦⢸⡟       │  Branches are limbs. Merges connect them.│
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢻⣿⡇       │  Every commit can be inspected with its  │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢹⡇       │  files and diff.                          │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢸⡇       │                                          │
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⢸⡇       └──────────────────────────────────────────┘
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⣦⣶⣼⣧⣶⣴
⠀⠀⠀⠀⠀⠀⠀⠀⠀⠀⠉⠉⠉⠉⠉⠉

┌─ install ───────────────────────────────────────────────────────┐
│  linux                                                          │
│  $ curl -fsSL https://molf1.github.io/albero/install.sh | sh   │
│                                                                 │
│  windows                                                        │
│  > irm https://molf1.github.io/albero/install.ps1 | iex        │
│                                                                 │
│  Remove with: albero uninstall                                  │
│  Distro packages: use your package manager.                     │
└─────────────────────────────────────────────────────────────────┘

┌─ usage ─────────────────────────────────────────────────────────┐
│  Run albero inside any Git repository.                           │
│                                                                 │
│  $ albero                                                       │
│                                                                 │
│  --config <path>                                                │
│  --dump <COLSxROWS>                                             │
│  --zoom <factor|max>                                            │
│  --focus <branch>                                               │
│  register [--quiet]                                             │
│  uninstall [--quiet]                                            │
│  --version                                                      │
│  --help                                                         │
└─────────────────────────────────────────────────────────────────┘

┌─ controls ──────────────────────────────────────────────────────┐
│  arrows / hjkl       navigate                                    │
│  +/-                 zoom                                        │
│  n / p               next / previous commit                      │
│  enter               inspect                                     │
│  tab                 switch panel                                │
│  1-9                 select merge parent                         │
│  home / end          scroll                                      │
│  pageup / pagedown   scroll                                      │
│  esc                 back                                        │
│  r                   reset / retry                               │
│  f1 / t              tree-only                                   │
│  q / ctrl+c          quit                                        │
│  mouse               drag, scroll, click                         │
└─────────────────────────────────────────────────────────────────┘

┌─ configuration ─────────────────────────────────────────────────┐
│  albero.toml or --config <path>                                 │
│                                                                 │
│  lookup order:                                                  │
│  --config                                                      │
│  ALBERO_CONFIG                                                  │
│  ./albero.toml                                                  │
│  ./.albero.toml                                                 │
│  global config                                                  │
│                                                                 │
│  themes: default, classic, moonlit, paper, sakura               │
│                                                                 │
│  [scene]                                                        │
│  motion, idle_animation (always / stop), idle_fps               │
│  leaves, insects, stars, comets, lake, rising_sun               │
│                                                                 │
│  [ui]                                                           │
│  minimap, minimap_corner                                        │
└─────────────────────────────────────────────────────────────────┘

┌─ build ─────────────────────────────────────────────────────────┐
│  Requires Rust 1.95+ and Git CLI for tests.                     │
│                                                                 │
│  $ cargo build --release                                        │
│  $ cargo fmt --check                                            │
│  $ cargo clippy --all-targets -- -D warnings                    │
│  $ cargo test                                                   │
└─────────────────────────────────────────────────────────────────┘

┌─ license ───────────────────────────────────────────────────────┐
│  GPL-3.0-only                                                   │
│                                                                 │
│  Copyright (C) 2026 MOLF1                                       │
│                                                                 │
│  See LICENSE and NOTICE.                                        │
└─────────────────────────────────────────────────────────────────┘


Albero. Copyright (C) 2026 MOLF1 https://github.com/molf1/albero
