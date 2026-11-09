# Glide

**A fast, light file explorer.** Native Rust with a [Slint](https://slint.dev) interface: the window appears in a
few dozen milliseconds, without a browser engine behind it.

![Glide](../docs/glide.png)

## Features

- **Tabs** (Ctrl+T, Ctrl+W, Ctrl+Tab, middle-click to close), with back/forward history per pane.
- **Two panes** side by side (Ctrl+E), Tab to switch, F6 copies to the other pane, Shift+F6 moves.
- **Breadcrumb address bar**: click a segment to jump, click the empty space (or Ctrl+L) to type a path;
  `%USERPROFILE%`, `%APPDATA%` and `~` are expanded.
- **Instant filter**: typing in the search box filters the current folder as you type.
- **Search** (Enter in the search box): recursive, on all cores, results stream in. Turn on **Contents** for full
  text search inside text files (UTF-8 and UTF-16, up to 20 MB each), with the matching line shown under each result.
- **Details or tiles** (Ctrl+1 / Ctrl+2). Both show **thumbnails** for photos (PNG, JPEG, GIF, WebP, BMP, TIFF, ICO)
  and **SVG** files, rendered in the background. Double-click opens, in both views.
- **Columns like Explorer**: right-click the column headers to add or remove Date modified, Date created, Type,
  Extension, Size, Attributes (R/H/S) and Folder; drag a header's edge to resize; click to sort. When they don't fit,
  the list scrolls sideways.
- **Folder tree** (Ctrl+Shift+E): Home, cloud folders and drives, opened down to the current folder.
- **Cloud folders** in the sidebar: every OneDrive account (personal and work), Google Drive, Dropbox, iCloud Drive.
- **Resizable panels**: drag the bars between the sidebar, the tree, the files and the preview. Widths, columns and
  panels are remembered (`%APPDATA%\Glide\settings.ini`).
- **Preview panel** (Ctrl+P): large image/SVG preview, the first lines of text and code files, and plain-language
  details (type, size, dates, number of items in a folder).
- **File operations**: copy/cut/paste (Ctrl+C/X/V), rename in place (F2 — only the name is selected, not the
  extension), new folder (Ctrl+Shift+N), new text document, move to the Recycle Bin (Delete), delete permanently
  with confirmation (Shift+Delete), copy path (Ctrl+Shift+C). Copies show progress, can be cancelled, keep the
  original dates, and never overwrite: a conflicting name becomes "name (2)".
- **Right-click menus** that fit what you clicked: a folder (open in a new tab, a new window, the other pane, paste
  into it), a file, several items, empty space (new folder, paste, view, refresh), or a search result (open its
  location here, in a new tab or in a new window).
- **Search results show where each file is**, relative to the searched folder, with the matching line.
- **Keyboard first**: arrows, Home/End, Page Up/Down, Enter, Backspace (up), Alt+←/→/↑, type a letter to jump to
  the next item starting with it, Esc to clear the selection or close search results.
- **Hidden files** follow your Windows setting (Explorer's "Show hidden files" and "Hide protected operating system
  files") at startup; Ctrl+H or the eye button toggles them instantly (no reload), and the status bar tells you how
  many items are hidden. Light and dark themes, a sidebar with your usual folders and drives (with free space).

Open a specific folder from the command line: `glide C:\Projects`.

## Why it starts fast

- The UI is compiled to native code at build time (`build.rs` runs `slint-build`): nothing is parsed at startup.
- No web view, no JavaScript runtime, no .NET runtime.
- The first folder is listed on a background thread; drives' free space is measured in the background too.
- Thumbnails are rendered by a small worker pool, newest requests first, and dropped if you have moved on.

## Architecture

```
crates/glide-core/   Everything except drawing — tested on its own
  listing.rs         Folder listing, natural sort ("file2" < "file10"), unique names
  ops.rs             Copy/move with progress & cancel, rename (Windows name rules), recycle bin
  search.rs          Parallel name + full-text search, UTF-16 aware
  preview.rs         Thumbnails (image crate, resvg for SVG) and text previews
  kind.rs, format.rs File families and friendly sizes/dates
  places.rs          Quick-access folders and drives

glide/
  ui/*.slint         The interface: theme, vector icons, panes, tabs, preview
  src/state.rs       Controller: tabs, panes, keyboard, actions; pushes state to the UI
  src/pane.rs        One file list: items, filter, selection, rows model
  src/workers.rs     Background jobs reporting back to the UI thread
```

## Build and run

```bash
cargo run -p glide --release
```

```bash
cargo test -p glide-core
```

On Linux, Slint needs the usual X11/Wayland libraries (`libxkbcommon-x11`, `libfontconfig`).

## Not there yet

- Drag and drop (between panes and with other apps) and the system clipboard for files (Glide's copy/paste is
  internal; Ctrl+Shift+C copies paths as text).
- Shell extensions in the right-click menu (7-Zip, Git…), real per-app icons, archives as folders.
- Watching folders for changes made by other apps (F5 refreshes).
- Remembering tabs between sessions.
