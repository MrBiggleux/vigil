# Vigil

**Understand what is slowing your computer down — in plain English.**

Vigil is a small desktop companion that does what Task Manager, Process Explorer and RAMMap do, but explains
it like a colleague would: *"Microsoft Teams holds 1.7 GB of memory — about a tenth of your RAM, spread over
9 processes."* It lives in the system tray, keeps watching in the background, and (later) will suggest and
apply optimizations automatically.

![Vigil overview](docs/overview.png)

## Features (v0.1)

| View | What it shows |
| --- | --- |
| **Overview** | An overall health verdict, processor / physical memory / virtual memory gauges with live history, the apps using the most, and the latest insights. |
| **Apps** | Processes grouped by app (40 `chrome.exe` become one "Google Chrome" row), sortable by processor, memory, virtual memory or disk. Expanding a row explains what the app is, offers a tip, and lists its processes. |
| **Memory** | A simplified RAMMap: where RAM goes (apps, Windows & drivers, other, available), how close you are to the commit limit, and the biggest memory users (physical vs. reserved). |
| **Insights** | Plain-English observations. Processor observations use a 60-second rolling window, so a short spike does not raise an alarm. |
| **Learn** | A glossary of the jargon (working set, commit, page file, standby…) and where to find each figure in Task Manager or Sysinternals tools. |

Closing the window hides it to the tray; sampling continues. Hovering the tray icon shows a one-line status.
While the window is hidden, Vigil skips sending data to the UI so that it stays light itself.

## Platform support

Windows is the primary target. The code is portable from day one:

- The UI and the tray run through [Tauri 2](https://tauri.app), which supports Windows, macOS and Linux.
- Measurements come from [`sysinfo`](https://crates.io/crates/sysinfo), which is cross-platform.
- Windows-only extras (commit charge, kernel pools, file cache, handle and thread counts via
  `GetPerformanceInfo`) live in `crates/vigil-core/src/platform.rs` behind `#[cfg(windows)]`. On other OSes
  they return `None` and the UI falls back to swap figures.
- The app catalog (`catalog.rs`) is Windows-flavored today; macOS/Linux entries can be added next to it.

## Getting started (Windows)

Prerequisites:

1. [Rust](https://rustup.rs) (stable, MSVC toolchain) and the *Desktop development with C++* workload from
   Visual Studio Build Tools.
2. [Node.js](https://nodejs.org) 20 or later.
3. WebView2: already installed on Windows 10 (recent builds) and Windows 11.

```bash
npm install
```

```bash
npm run tauri dev
```

Build an installer (`.msi` and `.exe` in `target/release/bundle/`):

```bash
npm run tauri build
```

### Working on the UI only

`npm run dev` opens the interface in a regular browser at http://localhost:1420 with simulated data from a
"busy office laptop" (`src/lib/mock.ts`). It is the fastest loop for design work: no Rust compilation, instant
hot reload.

### Tests

```bash
cargo test -p vigil-core
```

The core tests cover formatting, the app catalog, grouping, every insight rule, and the JSON contract with the
TypeScript types.

## Architecture

```
crates/vigil-core/      The brain — pure Rust, no UI dependency
  sampler.rs            Reads CPU, memory, processes; groups processes into apps
  insights.rs           Rolling history + rules that write plain-English observations
  catalog.rs            "What is MsMpEng.exe?" — friendly names, descriptions, tips
  platform.rs           OS-specific extras (Windows commit charge…)
  format.rs             "1.2 GB", "about a quarter"
  model.rs              Data shapes sent to the UI

src-tauri/              Desktop shell
  src/lib.rs            Background sampler thread, tray icon, close-to-tray, commands

src/                    React + TypeScript UI (Vite)
  hooks/useReport.ts    Subscribes to live reports, keeps chart history
  lib/backend.ts        Tauri bridge, with the mock fallback for the browser
  lib/types.ts          Mirrors model.rs
  views/                Overview, Apps, Memory, Insights, Learn
  components/           Gauge, Sparkline, InfoTip, InsightCard, Sidebar…
```

Data flow: a background thread calls `Monitor::tick()` every 1.5 s (adjustable in the sidebar). The resulting
`Report` is stored for the `latest_report` command and emitted as a `report` event to the window.

Keeping the interpretation in `vigil-core` means the same brain can later power automatic optimizations, a
CLI, or a Windows service without touching the UI.

## React tips for an Angular developer

The code includes a few comments marked *React tip*. In short:

| Angular | React (in this codebase) |
| --- | --- |
| Injectable service + `ngOnInit` / `ngOnDestroy` | A custom hook (`useReport`) with `useEffect` and its cleanup function |
| `@Input()` | Props (`<Gauge value={…} />`) |
| Pure pipe | A plain function, or `useMemo` when the computation is expensive (`Apps.tsx`) |
| `*ngFor` + `trackBy` | `array.map()` + `key` |
| `*ngIf` | `{condition && <Element />}` |
| Angular animations | [`motion`](https://motion.dev): `layout` animates list reordering, `AnimatePresence` animates elements leaving |
| Component state | `useState`; always use the functional form `setX(prev => …)` when the new value depends on the old one |

## Roadmap ideas

- **Automatic optimizations**: suggest, then (with consent) apply actions such as trimming idle apps' working
  sets, restarting Teams overnight, pausing OneDrive during builds.
- **Notifications** when the PC has been strained for a while, with the culprit's name.
- **Start with Windows** (`tauri-plugin-autostart`).
- Friendly names for any executable using its version information (*FileDescription*).
- **End process** and **open file location** actions from the Apps view.
- Longer history (a timeline of the day) stored locally, to answer *"why was my PC slow at 10 am?"*.
- Process Monitor-style activity (which files an app is hammering) via ETW.

## License

MIT
