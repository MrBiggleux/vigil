# Vigil — native version (pilot)

Vigil with a native Rust interface (Slint) instead of Tauri + WebView2 +
React. The services (`crates/vigil-app`: sampler, Activity journal, history,
health, optimizer, identity…) run in the same process; the window reads
their state directly: no web view, no IPC, no JSON. The one exception is the
AI assistant: it opens in its own window and process (the same executable run
with `--assistant`, see below), only when it is asked for.

The Tauri version (`src-tauri` + `src/`) stays the reference until the native
one reaches parity. Both share the same data folder
(`%APPDATA%\app.vigil.monitor` on Windows), so settings, history and
Activity carry over — run one or the other, not both at once.

## Build and run

The UI kit is the `vendor/bestiaire` submodule: after a clone, run
`git submodule update --init` once (or clone with `--recurse-submodules`).

```bash
npm ci
npm run build:assistant              # the AI assistant's page, embedded at build time (dist-assistant/)
cargo run -p vigil-native            # debug
cargo build -p vigil-native --release
```

**One file to ship**: `target/release/vigil-native(.exe)`. The AI assistant's
window lives in the same executable (it starts itself again with
`--assistant` when the assistant is asked for). Built before
`npm run build:assistant`, the assistant still opens but shows how to build
its page. On Windows the executable carries Vigil's icon, its name and
version (what Explorer and Task Manager show) and a manifest: the user's own
rights (no UAC prompt), sharp on every screen, long paths. They come from
`build.rs` (`winresource`: `rc.exe` from the Windows SDK, installed with the
Visual Studio Build Tools; `windres` when building from Linux with mingw).
Only the assistant needs the WebView2 runtime, which Windows 10 and 11 have.

On Linux the assistant needs WebKitGTK (`libwebkit2gtk-4.1-dev` to build).
Without it: `cargo build -p vigil-native --no-default-features`, and the
assistant is then looked for as a separate `vigil-assistant` executable next
to Vigil (`cargo build -p vigil-assistant`).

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
- `VIGIL_VIEW=apps`: open on a given page (screenshots, tests). `VIGIL_SETTINGS=2`: open Settings on a tab.
- `VIGIL_ANALYZE=C:\`: analyze a drive, open its whole tree and print the number of rows on the standard error
  (`packaging/windows/smoke.ps1`, run by the CI).
- `VIGIL_UPDATE=ready` (or `download`, `manual`), with `VIGIL_MOCK=1`: a simulated update of Vigil.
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
| Activity | Ported: journal by day (a virtualised list), filters, events marked read after a moment, clear history, notification settings, link to the weekly report; quiet alerts (once a day, no notification) |
| Timeline | Ported: 1 h / 6 h / 24 h / 7 days, processor-memory and disk-network charts with slowdowns and gaps shaded, dashed virtual memory and background work, slowdown list, what was running at a picked moment; reloads every minute while on screen |
| Weekly report | Ported: week picker, make a report now, copy as text, verdict, figures against last week, day by day, worst slowdown and culprits, background work, recommendations, heaviest apps, health, leaks, updates, drive; teaser on Overview |
| Services, Updates, Storage, System info | Ported (see their pages) |
| Crashes | New (not in the web version): crashes of the last 30 days from the event logs, clues before each one, likely causes, main suspects, apps that crashed, "Investigate with AI" |
| Insights | Ported: every insight, most serious first, with detail, suggestion and "Ask AI" on hover |
| Learn | Ported: the glossary in two columns balanced by height, one entry open at a time, unfolding |
| Settings | Resizable dialog with tabs: language, start with the system, refresh interval, weekly report, memory Live mode, Updates; the AI tab opens the assistant window on its settings |
| Tray, notifications, single instance, close to tray | Ported (tray: Windows) |
| AI assistant | In its own window, on demand (below) |

## The AI assistant: a web view on demand

The assistant streams Markdown answers and has a rich settings form; it is
also opened now and then, and off by default. So it keeps the web version's
React panel, in a separate process that exists only while its window is open
(Vigil's own executable, started again with `--assistant`):

- `crates/vigil-ai`: providers, streaming, Copilot CLI, keys in the system's
  vault. Shared with the Tauri version (`src-tauri/src/ai` only wraps it).
- `vigil-assistant` (a library linked into Vigil, also a binary of its own for
  development): a window (tao) with the system's web view (wry: WebView2
  on Windows, WebKitGTK on Linux), the page embedded in the binary and served
  from a custom protocol (no server, no network for the page). Keys never
  reach the page: it asks Rust, which calls the provider.
- The page: `assistant.html` / `src/assistant.tsx`, the AI panel and its
  settings; `src/lib/bridge.ts` replaces Tauri's IPC by wry's.
- `vigil-native/src/assistant.rs`: starts it (sidebar launcher, `Ctrl+J`,
  "Analyze with AI", "Ask AI" on an app or an insight, Settings › AI), sends
  it the reports while it is open, one JSON object per line on its standard
  input (`vigil-assistant/src/protocol.rs`). A second request goes to the
  open window. When Vigil quits, the assistant's input closes and it quits.

Closing the window ends the process, so all of the web view's memory goes
back to the system. With `VIGIL_MOCK=1` the assistant answers with a
simulated provider: no paid call, no network.

Not sent to the assistant yet: Services, Updates, Storage, System info and
Timeline data that the web version adds to its context when those pages are
open; the assistant gets the live report (and the history it gathers while
open).


## Layout

- The UI kit comes from Bestiaire: the submodule `vendor/bestiaire` (after a
  clone: `git submodule update --init`), crate `bestiaire-slint`. `build.rs`
  declares it as the Slint library `bestiaire`; pages import
  `{ Theme, Icons, Card, Button, … } from "@bestiaire/kit.slint"`. Its
  components, design tokens (`Theme`), generic icons (`Icons`) and chart path
  helpers (`bestiaire_slint::chart`) are documented in
  `vendor/bestiaire/docs/KIT.md` ("Slint kit"). Fix a kit defect in the
  bestiaire repository, then move the submodule; never edit `vendor/`.
- `ui/theme.slint`: Vigil's own colours (`VigilTheme`: measures, app
  categories). Vigil's accent is set through the kit's hook (`init` of
  `AppWindow` in app.slint).
- `ui/icons/`: Vigil's own icons (navigation, health checks), tinted by `Icon`.
- `ui/views/`: Vigil's pages; `ui/app.slint`: the window.
- `src/controller.rs`: turns reports into what the page on screen shows,
  patching list models row by row.
- `src/pages.rs`: Activity, Timeline and Weekly report, built when opened and
  when their files change, never at every report.
- `src/host.rs`: what vigil-app sees of the window (events, notifications,
  visibility).
- `lang/fr/LC_MESSAGES/vigil-native.po`: the French translation of the
  interface, bundled into the binary. Texts from the engine come from
  `vigil_core::tr!`. The kit has no texts of its own: every label comes from
  Vigil.

## Pitfalls of the software renderer

The rules (whole-number path coordinates, no `clip` or gradient for rounding,
accents, fact grids, bars, discs, tooltips through `TipLayer`) are in the
kit's documentation: `vendor/bestiaire/docs/KIT.md`, "Pitfalls of the software
renderer". Two more, for Vigil's own components:

- **A `FocusScope` must sit under the touch areas** it serves (declare it
  first), or it takes the mouse clicks itself.
- **A layout inside a chip or tag**: give it `width: self.preferred-width`,
  or the spare width goes into its first child and the padding goes uneven.

