# Vigil — native version (pilot)

Vigil with a native Rust interface (Slint) instead of Tauri + WebView2 +
React. The services (`crates/vigil-app`: sampler, Activity journal, history,
health, optimizer, identity…) run in the same process; the window reads
their state directly: no web view, no IPC, no JSON.

The Tauri version (`src-tauri` + `src/`) stays the reference until the native
one reaches parity. Both share the same data folder
(`%APPDATA%\app.vigil.monitor` on Windows), so settings, history and
Activity carry over — run one or the other, not both at once.

## Build and run

```bash
cargo run -p vigil-native            # debug
cargo build -p vigil-native --release
```

Options:

- `--minimized`: start in the tray (what "start with Windows" uses).
- `VIGIL_RENDERER=software` (default): Slint's software renderer. No GPU
  needed, so it is the robust choice on virtual machines and remote
  desktops, and the lightest in memory.
- `VIGIL_RENDERER=femtovg`: OpenGL renderer (smoother on big screens when a
  GPU is there). `SLINT_BACKEND` set directly wins over `VIGIL_RENDERER`.
- `VIGIL_PERF=1`: one line per minute in `perf.log` in the data folder
  (tick timings, Vigil's own memory and handles, cache sizes), same as the
  Tauri version.
- `VIGIL_VIEW=apps`: open on a given page (screenshots, tests).
- `VIGIL_MOCK=1`: a simulated work laptop instead of the real measurements,
  the same as the web preview's (`src/lib/mock.ts`), to compare both
  versions screen by screen. With `VIGIL_THEME=dark|light`,
  `VIGIL_SIZE=1400x900` and `VIGIL_EXPAND=chrome` (opens an app in Apps).

Keyboard: `Ctrl+,` opens Settings, `Escape` closes dialogs and lists, `Tab`
moves through the controls (a focus ring shows where), `Enter` / `Space`
press the focused control, arrows move segmented controls and lists.

## What is ported

| Page | State |
|---|---|
| Overview | Ported: health, measures with rings and sparklines, top consumers, insights |
| Apps | Ported: sort and pause sorting, filters (all / mine / background), chart of the four leaders + whole PC, expandable detail with identity card, per-app charts, process table with sortable and resizable columns, end task with confirmation |
| Memory | Ported: composition, virtual memory, biggest users, memory optimizer with Live mode and real levers |
| Settings | Resizable dialog with tabs (General ported; AI and Updates point to the current version): language, start with the system, refresh interval, memory Live mode |
| Tray, notifications, single instance, close to tray | Ported (tray: Windows) |
| Storage, Updates, Services, System info, Insights, Activity, Timeline, Weekly report, Learn, AI assistant | Not yet: a page offers to open the current version |

## Layout

- `ui/theme.slint`: design tokens (the only place with colours).
- `ui/kit/`: generic components with no Vigil logic (Card, SectionTitle,
  StatusChip, Pill, Count, Badge, Button, IconButton, Icon, Kbd, InfoTip,
  FocusRing, Segmented, Toggle, CheckBox, FillBar, Select, Modal, Dialog,
  LineChart) — candidates for a shared Bestiaire UI kit.
- `ui/icons/`: the web version's line icons as SVG files (one colour,
  tinted by `Icon`).
- `ui/views/`: Vigil's pages; `ui/app.slint`: the window.
- `src/controller.rs`: turns reports into what the page on screen shows,
  patching list models row by row.
- `src/host.rs`: what vigil-app sees of the window (events, notifications,
  visibility).
- `lang/fr/LC_MESSAGES/vigil-native.po`: the French translation of the
  interface, bundled into the binary. Texts from the engine come from
  `vigil_core::tr!`.
