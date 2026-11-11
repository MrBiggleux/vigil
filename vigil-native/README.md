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
  `VIGIL_SIZE=1400x900`, `VIGIL_EXPAND=chrome` (opens an app in Apps) and
  `VIGIL_PICK=1` (picks the latest slowdown in the Timeline).

Keyboard: `Ctrl+,` opens Settings, `Escape` closes dialogs and lists, `Tab`
moves through the controls (a focus ring shows where), `Enter` / `Space`
press the focused control, arrows move segmented controls and lists.

## What is ported

| Page | State |
|---|---|
| Overview | Ported: health, measures with rings and sparklines, top consumers, insights |
| Apps | Ported: sort and pause sorting, filters (all / mine / background), chart of the four leaders + whole PC, expandable detail with identity card, per-app charts, process table with sortable and resizable columns, end task with confirmation |
| Memory | Ported: composition, virtual memory, biggest users, memory optimizer with Live mode and real levers |
| Activity | Ported: journal by day (a virtualised list), filters, events marked read after a moment, clear history, notification settings, link to the weekly report |
| Timeline | Ported: 1 h / 6 h / 24 h / 7 days, processor-memory and disk-network charts with slowdowns and gaps shaded, dashed virtual memory and background work, slowdown list, what was running at a picked moment; reloads every minute while on screen |
| Weekly report | Ported: week picker, make a report now, copy as text, verdict, figures against last week, day by day, worst slowdown and culprits, background work, recommendations, heaviest apps, health, leaks, updates, drive; teaser on Overview |
| Services, Updates, Storage, System info | Ported (see their pages) |
| Insights | Ported: every insight, most serious first, with detail, suggestion and "Ask AI" on hover |
| Learn | Ported: the glossary in two columns balanced by height, one entry open at a time, unfolding |
| Settings | Resizable dialog with tabs (General and Updates ported; AI points to the current version): language, start with the system, refresh interval, weekly report, memory Live mode |
| Tray, notifications, single instance, close to tray | Ported (tray: Windows) |
| AI assistant | Not yet: a page offers to open the current version |

## Layout

- `ui/theme.slint`: design tokens (the only place with colours).
- `ui/kit/`: generic components with no Vigil logic (Card, SectionTitle,
  StatusChip, Pill, Count, Badge, Button, IconButton, Icon, Kbd, InfoTip,
  FocusRing, Segmented, Toggle, CheckBox, FillBar, Select, Modal, Dialog,
  LineChart with bands, time axis and a picked point, FilterChip) — candidates for a shared Bestiaire UI kit.
- `ui/icons/`: the web version's line icons as SVG files (one colour,
  tinted by `Icon`).
- `ui/views/`: Vigil's pages; `ui/app.slint`: the window.
- `src/controller.rs`: turns reports into what the page on screen shows,
  patching list models row by row.
- `src/pages.rs`: Activity, Timeline and Weekly report, built when opened and
  when their files change, never at every report.
- `src/host.rs`: what vigil-app sees of the window (events, notifications,
  visibility).
- `lang/fr/LC_MESSAGES/vigil-native.po`: the French translation of the
  interface, bundled into the binary. Texts from the engine come from
  `vigil_core::tr!`.

## Pitfalls of the software renderer

The default renderer (no GPU) draws some things differently from a browser.
Follow these rules on every page; the kit already does the work.

- **`clip: true` clips to the square box**, never to `border-radius`. Don't
  rely on it to round anything.
- **Gradients ignore `border-radius`**: a gradient background is drawn square
  (a second, square border appears around rounded buttons). Use
  `RoundedFill` (kit/shape.slint) for a rounded gradient.
- **Left accents** on a rounded box (CSS `border-left`): use `AccentBar` (the
  accent alone, first child at x: 0) or `AccentCallout` (tinted box, accent,
  content). Never a narrow `Rectangle` at x: 0.
- **Content that bleeds to a card's edges** (a sparkline, a full-width strip):
  end the card with `CornerMask` (or `Card { masked: true }`) so it follows
  the rounded corners.
- **Stacked bars** (memory, disk usage): `BarPiece` per segment, rounded at
  the bar's two outer ends, with a small gap between segments; or
  `SegmentBar` when Rust gives the colours.
- **Rows of small fact tiles**: `FactGrid` (equal columns and heights, same
  gaps both ways). A `HorizontalLayout` of tiles shares the width by their
  text and comes out uneven.
- **Spheres and discs with shading**: a radial gradient that becomes
  transparent at 70.7 % draws a clean disc (see `StatusOrb` in kit/orb.slint);
  never stack discs.
- **Tooltips**: `InfoTip` hands its text to the window's `TipLayer`, drawn
  last in app.slint, so no card clips it. Don't draw bubbles inside cards.
- **A `FocusScope` must sit under the touch areas** it serves (declare it
  first), or it takes the mouse clicks itself.
- **A layout inside a chip or tag**: give it `width: self.preferred-width`,
  or the spare width goes into its first child and the padding goes uneven.
- **Numbers written into a path's `commands` must be whole numbers.** Slint
  writes a decimal number in the display language: "4,06" in French breaks
  the path, which then draws nothing. Work in hundredths of a pixel and
  `Math.round` (see `AccentBar`, `Spinner`).
