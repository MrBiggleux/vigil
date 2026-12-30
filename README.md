# Vigil

**Understand what is slowing your computer down — in plain English.**

Vigil is a small desktop companion that does what Task Manager, Process Explorer and RAMMap do, but explains
it like a colleague would: *"Microsoft Teams holds 1.7 GB of memory — about a tenth of your RAM, spread over
9 processes."* It lives in the system tray, keeps watching in the background, and (later) will suggest and
apply optimizations automatically.

![Vigil overview](docs/overview.png)


> **Also in this repository: [Glide](glide/README.md)**, a fast and light file explorer (native Rust + Slint): tabs,
> two panes, instant filter, full-text search, SVG and photo thumbnails, preview panel, file operations.

## Features (v0.1)

| View | What it shows |
| --- | --- |
| **Overview** | An overall health verdict, processor / physical memory / virtual memory gauges with live history, the apps using the most, and the latest insights. |
| **Apps** | Processes grouped by app (40 `chrome.exe` become one "Google Chrome" row), sortable by processor, memory, virtual memory or disk. Expanding a row explains what the app is, offers a tip, and lists its processes. |
| **Temperatures** | On the Overview: the machine's temperature (its thermal zones) and a tile per part — processor, graphics card (with its fan), disks, battery — each judged against what that kind of part is built for (70 °C is fine for a processor, hot for a disk). Read without administrator rights: thermal zones, the graphics card's own sensor (Task Manager's source), NVMe/SATA disks; the processor's cores and the motherboard when LibreHardwareMonitor runs. A part that stays hot for 2 minutes is written to Activity. Native version. |
| **Memory** | A simplified RAMMap: where RAM goes (apps, Windows & drivers, other, available), how close you are to the commit limit, and the biggest memory users (physical vs. reserved). |
| **Insights** | Plain-English observations. Processor observations use a 60-second rolling window, so a short spike does not raise an alarm. |
| **Storage** | TreeSize-style folder sizes (parallel scan, drill-down, largest files) and a safe clean-up of temporary files and Temporary ASP.NET Files. See below. |
| **System info** | AIDA64-style inventory: computer, processor, memory modules and free slots, graphics drivers, disks (type, NVMe, health), battery wear, monitors, network adapters, Windows version, startup programs, installed programs, .NET runtimes/SDKs, running services, security — each with a plain-English verdict. |
| **Updates** | Installed software and available updates from winget and Chocolatey (merged from the former Ressac app): update one app or all, per-app rules (always latest / stay on a major version / ignore), specific versions, download installers or run them interactively, background checks with notifications. See below. |
| **Services** | Windows services with their status and start type at a glance (icon, colour and words), plain-English advice (essential / be careful / safe to change / start when needed), start, stop, restart, pause, and start type (automatic, delayed, manual, disabled). Essential services are protected; changes need administrator rights ("Restart as administrator" button) and are logged in Activity. |
| **Crashes** | Blue screens, sudden stops and forced shutdowns of the last 30 days, from Windows' event logs: what each stop code means, what Windows wrote just before (hardware, disk, graphics, overheating, drivers and updates installed), what Vigil measured, the likely causes — and the AI assistant to investigate further. Native version. See below. |
| **Activity** | A timeline of what happened — problems, when they went away, what you did (ended tasks, clean-ups) and AI answers — with Windows notifications and in-app toasts. See below. |
| **AI assistant** | Ask Claude, OpenAI, Gemini or a local model to analyze what you are looking at, live. See below. |
| **Learn** | A glossary of the jargon (working set, commit, page file, standby…) and where to find each figure in Task Manager or Sysinternals tools. |

Closing the window hides it to the tray; sampling continues. Hovering the tray icon shows a one-line status.
While the window is hidden, Vigil skips sending data to the UI so that it stays light itself.

## Updates (formerly Ressac)

Ressac — the app that listed installed software and its updates — now lives inside Vigil, so one tray icon
watches both the computer's health and its software.

- **Sources**: winget and Chocolatey, queried in parallel; the same app known to both is shown once (strict
  matching: same normalised name *and* same installed version). Sources can be turned off in *Settings*.
- **Update** one app or **Update all**, one at a time, with live progress. Per-app rules: *Always latest*,
  *Stay on 128.x* (only builds of that major version — handy for long-term-support releases), or *Ignore*.
- Pick a **specific version**, **download the installer** (to `Downloads\Vigil` by default) or **install with the
  app's own wizard** when its installer has no silent mode.
- **Background checks** every few hours (configurable), even from the tray: new versions are announced once, in
  Activity and as a notification. The tray tooltip shows how many updates are waiting.
- **Start with Windows** (quietly, in the tray).
- On first launch, Vigil imports Ressac's settings (rules, sources, download folder, background checks).
- Official app icons are read from Windows (registry `DisplayIcon`), cached, with coloured initials as a fallback.

### Vigil's own updates

Vigil looks for its new versions in this repository's releases (shortly after it starts, then every 6 hours),
downloads the one for your system and checks it against the release's `SHA256SUMS.txt`. Nothing is installed without
you: *Update ready* appears in the side bar, and **Restart and update** (*Settings › Updates*) takes a few seconds.

| Copy of Vigil | Update |
| --- | --- |
| Windows, `Vigil-Setup` | One click |
| Linux, AppImage | One click, the file is replaced in place |
| Windows portable, `.deb`, `.rpm`, macOS | Vigil tells you and opens the download page |

Beta versions are offered to those who already run one, or who ask for them. Both can be turned off in *Settings ›
Updates*. The request carries only Vigil's version. The checksum proves the file is the published one, not who
published it: packages have no signature of their own yet.

## Activity and notifications

Vigil keeps watching from the tray and writes an **activity journal** (saved to disk, so it survives restarts):

- a **problem** is recorded once it has lasted 10 seconds (no alarm for a short spike), then not repeated for
  15 minutes — unless it gets worse, which is announced straight away;
- **"Resolved: …"** when an announced problem has been gone for 30 seconds, and **"Your PC is back to normal"**;
- **drives almost full** (checked every 5 minutes);
- **scripts run in the background** (PowerShell, batch files, VBScript, HTA, Python): their name and who started them
  — a scheduled task, an IT agent, a program. See below;
- **your actions**: ended tasks and clean-ups, with their outcome; **AI answers** that arrive while the panel is closed.

**Background scripts** (Windows): Vigil looks at the list of processes every second, since most scripts end before a
normal measurement. A script counts as "in the background" when nobody sees it: started by a scheduled task, a
service or an IT agent, by a program without a window, or hidden on purpose (`-WindowStyle Hidden`, `wscript`). What
you run in a terminal or an editor is left alone. The same script is noted once every 6 hours, without a
notification; its command line is never written to the journal. Limits: a script shorter than a second can be missed,
and the name of another account's script (SYSTEM…) needs administrator rights. While it runs, its process shows the
script's name in *Apps*. Find them all with Activity's *Background* filter.

**Quiet alerts**: an alert you can't do anything about (a full drive you have no rights to clean) can be made quiet
from its line in Activity. It is then written in the journal once a day — the first time it shows up after Vigil starts
or a new day begins — and again only if it changes (gets worse, goes away), never as a notification. The list of quiet
alerts, with *Notify again*, is under the notification settings. Native version.

New events show as **Windows notifications** (by default only for problems, and only while Vigil is in the
background) and as **toasts** inside the app. The tray tooltip counts unread events, the Overview opens with
*"5 things happened while you were away"*, and the AI assistant can summarise the history from the Activity view.

## Crashes (native version)

Vigil reads the System and Application event logs with `wevtutil` (no administrator rights needed) a little after it
starts — Windows logs a crash as it starts again — and whenever the page is opened. For each crash of the last 30 days:

- **what kind**: a blue screen (with its stop code, e.g. `VIDEO_TDR_FAILURE (0x00000116)`, explained in plain words),
  a sudden stop without a stop code (power cut, freeze, overheating), or a forced shutdown (the power button held);
- **what Windows wrote just before**: hardware errors (WHEA), disk and file system errors, graphics driver resets,
  the processor slowed down by the firmware, virtual memory running out — and drivers or Windows updates installed in
  the days before;
- **what Vigil measured** in the minutes before, when it was running (processor, memory, the heaviest apps);
- **the likely causes**, from simple rules (stop code, clues, repeats), summed over the month as *main suspects*.

A new crash is written to Activity, with a link to the page. *Investigate with AI* (or *Ask AI about this crash*)
sends the assistant a dossier of all this, plus the health checks and graphics drivers, and asks for the likely cause,
how sure it is, and what to try first. The dossier never includes the computer's name, user names, file paths
(the memory dump's path, an app's folder) or device serial numbers. Rules and dossier: `crates/vigil-core/src/crashes/`.

## Storage

**Space usage** lists your drives with a plain-English verdict ("Getting full — keep 10–15% free…"). *Analyze*
scans a drive or any folder using every processor core, then shows a tree ranked from biggest to smallest, a bar
of the main sub-folders, and the 100 largest files. Double-click (or *Zoom*) to drill into a folder; *Show* opens
it in Explorer. Links and junctions are not followed, and OneDrive "online-only" files count as zero because they
take no room on the disk. Folders that need administrator rights are reported, not silently ignored.

**Clean up** removes disposable files from fixed, well-known locations only:

| Target | Location | Safety rule |
| --- | --- | --- |
| Your temporary files | `%TEMP%` | Files changed in the last 24 h are kept |
| Windows temporary files | `%WINDIR%\Temp` | Same; mostly needs administrator rights |
| Temporary ASP.NET Files | `%TEMP%\Temporary ASP.NET Files` and `%WINDIR%\Microsoft.NET\Framework(64)\v4.0.30319` / `v2.0.50727` | Locked files (a running IIS, IIS Express or debug session) are skipped |

Vigil measures first, asks for confirmation, then deletes. Files in use are never forced; they are counted and
reported. The target folders themselves are never removed, and a guard refuses any root such as a drive, the user
profile or `C:\Windows`.

## System info

Windows details come from WMI and the registry (`crates/vigil-core/src/inventory/windows.rs`); macOS and Linux show
what `sysinfo` knows (processor, memory, drives, network, temperatures, OS). Every group can carry a verdict, for
example *"The battery holds 74% of its original capacity"*, *"16 programs start with Windows — a lot"*, *"All memory
slots are used: upgrading means replacing modules"*, or *"A graphics driver is about 2 years old"*.

Search filters every field and table row; tables sort by clicking a column. Identifying details (serial number,
domain, computer name) are blurred until you click *Show private*, and are never sent to the AI assistant. *Copy
report* puts a plain-text version on the clipboard, handy for an IT ticket.

## AI assistant

Open it with **Ask AI** in the sidebar (or `Ctrl+J`), the **Analyze with AI** button on the overview, **Ask AI** on
any insight, or **Ask AI about …** on an app in the Apps view.

- **Providers**: Claude (Anthropic), OpenAI (or any OpenAI-compatible endpoint: Azure, OpenRouter, a company
  gateway…), Gemini (Google), **GitHub Copilot** through the official Copilot CLI, and **local models** through
  Ollama or LM Studio, where nothing leaves the computer.
- **View-aware**: the assistant receives a summary of the live numbers relevant to the current screen (plus the
  selected app's processes when you ask about an app) and answers in plain English with prioritized actions.
  Answers stream in as they are written; follow-up questions always carry fresh data.
- **Live analysis** (opt-in): when the PC's health gets worse, Vigil asks for an analysis on its own, at most every
  5 minutes. A dot on *Ask AI* tells you a new answer is waiting.
- **Privacy**: only app names and resource figures are sent. The machine name, file paths, command lines and
  documents are never included. Each answer has a **Data sent** section showing the exact text.
- **API keys** are stored in the OS vault (Windows Credential Manager, macOS Keychain, Linux keyring), never in a
  file, and never reach the web view: requests are made from Rust (`src-tauri/src/ai/`). HTTPS uses the OS
  certificate store and system proxy, so it works behind most corporate proxies.

### Using GitHub Copilot

Vigil drives GitHub's official [Copilot CLI](https://github.com/github/copilot-cli), so any Copilot plan works and
Vigil never handles your GitHub password or token.

```bash
winget install GitHub.Copilot
```

Then *Ask AI* → ⚙ → **Copilot** → **Sign in with GitHub**: Vigil runs `copilot login --device-code`, shows the
code (already copied to the clipboard) and opens github.com/login/device; approve there and you are done. The CLI
keeps the credential in the system credential store. *Load models* lists the models your CLI offers (`auto` lets
Copilot choose). Prompts are sent on standard input in non-interactive mode (`copilot -s --stream on`), from an
empty folder, with no tool allowed: Copilot can only answer, never edit files or run commands. A fine-grained
token with the "Copilot Requests" permission can be saved instead of signing in.

### Using a local model (Ollama)

```bash
ollama pull llama3.2
```

Then in Vigil: *Ask AI* → ⚙ → **Local** → *Load models* → pick the model. LM Studio works the same way with its
server address `http://localhost:1234/v1`.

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

### Native version: one executable to deploy

The native version (Slint, no web view) builds into a single file, the AI assistant's window included. Clone with
the UI kit submodule (`git clone --recurse-submodules`, or `git submodule update --init`), then:

```bash
npm ci
```

```bash
npm run build:assistant
```

```bash
cargo build --release -p vigil-native
```

Copy `target\release\vigil-native.exe` anywhere and run it: it carries its icon, version and manifest (no
administrator rights asked). See [vigil-native/README.md](vigil-native/README.md).

### Releases (installer)

Pushing a tag `v*` runs `.github/workflows/release.yml`, which builds on Windows, macOS and Linux and, once all have
succeeded, publishes one release with:

- `Vigil-Setup-<version>.exe`: a per-user installer, **no administrator rights needed** (installs to
  `%LOCALAPPDATA%\Programs\Vigil`), in English or French, with a Start menu shortcut, *Start with Windows*
  (the same setting as in Vigil), an optional desktop shortcut, and an entry in *Installed apps*. Updating installs
  over the previous version and keeps the user's choices; uninstalling asks before deleting settings and history.
  Silent install for IT: `Vigil-Setup-<version>.exe /S`.
- `Vigil-<version>-portable.zip`: `Vigil.exe` and its license, nothing to install.
- `Vigil_<version>_aarch64.dmg`: macOS 11 or later, Apple Silicon.
- `.AppImage`, `.deb` and `.rpm`: Linux, x64 and ARM64.
- `SHA256SUMS.txt`. Every file also has a provenance attestation: `gh attestation verify <file> -R MrBiggleux/vigil`.

Vigil is made for Windows first: on macOS and Linux it has no tray icon (closing the window quits), and the pages
that read Windows itself (services, crashes, updates…) have little or nothing to show.

The tag must match `[workspace.package] version` in `Cargo.toml`, the version shown in Explorer and
*Installed apps*:

```bash
git tag v0.2.0
```

```bash
git push origin v0.2.0
```

A tag with a hyphen (`v0.2.0-beta.1`) makes a pre-release. *Run workflow* in the Actions tab builds the same files
as artifacts, without a release.

The macOS application is signed and notarized when the Apple secrets exist
([docs/MACOS_SIGNING.md](docs/MACOS_SIGNING.md)); otherwise its first launch must be allowed in System Settings ›
Privacy & Security. On Windows, with a code-signing certificate in the `WINDOWS_CERT_PFX` and
`WINDOWS_CERT_PASSWORD` secrets, `Vigil.exe` and the installer are signed (see `packaging/windows/sign.ps1`);
without one they are not, and SmartScreen shows "Unknown publisher". The installer script,
`packaging/windows/vigil.nsi`, also builds on Linux or macOS with `makensis` (`apt install nsis`).

### Working on the UI only

`npm run dev` opens the interface in a regular browser at http://localhost:1420 with simulated data from a
"busy office laptop" (`src/lib/mock.ts`). It is the fastest loop for design work: no Rust compilation, instant
hot reload.

### Tests

```bash
cargo test -p vigil-core
```

CI (`.github/workflows/ci.yml`) builds and tests the whole workspace on Windows, macOS and Linux, on pull requests
and on `main`.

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
  src/ai/               AI providers (streaming over SSE), settings, OS-vault key storage

src/                    React + TypeScript UI (Vite)
  hooks/useReport.ts    Subscribes to live reports, keeps chart history
  lib/backend.ts        Tauri bridge, with the mock fallback for the browser
  lib/types.ts          Mirrors model.rs
  lib/ai.ts             AI bridge (with a simulated assistant for browser preview)
  lib/aiContext.ts      System prompt + the data summary sent to the AI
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

- Let the AI propose actions Vigil can apply with one click (with confirmation).
- Attach a screenshot of the current view for multimodal models.
- **Automatic optimizations**: suggest, then (with consent) apply actions such as trimming idle apps' working
  sets, restarting Teams overnight, pausing OneDrive during builds.
- **Notifications** when the PC has been strained for a while, with the culprit's name.
- **Start with Windows** (`tauri-plugin-autostart`).
- Friendly names for any executable using its version information (*FileDescription*).
- **End process** and **open file location** actions from the Apps view.
- Longer history (a timeline of the day) stored locally, to answer *"why was my PC slow at 10 am?"*.
- Process Monitor-style activity (which files an app is hammering) via ETW.

## License

Copyright (C) 2026 MrBiggleux

Vigil and Glide are free software: you can redistribute them and/or modify them under the terms of the
[GNU General Public License](LICENSE) as published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version. They come without any warranty.

The interfaces are built with [Slint](https://slint.dev), used under its GPL-3.0 license, so the built
executables are distributed under GPL-3.0. Versions up to 0.3.0 were released under the MIT License.
The `vendor/bestiaire` submodule keeps its own license (MPL-2.0).
