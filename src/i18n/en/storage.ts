// Texts of the storage area. English is the reference; fr/storage.ts mirrors these keys.
const n = (v: number) => v.toLocaleString("en-GB");
const s = (v: number) => (v === 1 ? "" : "s");

export const storage = {
  title: "Storage",
  subtitle: "See what fills your drives, folder by folder, and safely clear disposable files.",
  tabs: { usage: "Space usage", cleanup: "Clean up" },

  // Space usage
  analyze: "Analyze",
  analyzeFolder: "Analyze a folder…",
  analyzing: (path: string) => `Analyzing ${path}`,
  starting: "Starting…",
  stop: "Stop",
  measured: "Measured",
  files: "Files",
  folders: "Folders",
  focusSummary: (size: string, files: number, dirs: number) =>
    `${size} · ${n(files)} file${s(files)} · ${n(dirs)} folder${s(dirs)}`,
  stoppedEarly: "Scan stopped early — figures are partial. ",
  scannedIn: (seconds: string) => `Scanned in ${seconds} s.`,
  unreadable: (count: number) =>
    ` ${n(count)} folder${s(count)} could not be read (run Vigil as administrator to include ${count === 1 ? "it" : "them"}).`,
  zoomHint: " Double-click a folder to zoom in.",
  largestFiles: "Largest files",
  largestFilesTip: "The 100 biggest single files found. Large .vhdx, .iso, .ost or backup files are frequent surprises.",
  show: "Show",
  idleTitle: "Where did my disk space go?",
  idleBody:
    "Pick a drive or a folder. Vigil measures every folder (using all processor cores) and ranks them from the biggest to the smallest, like TreeSize. Nothing is changed on your disk.",
  segment: (name: string, size: string) => `${name}: ${size}`,

  // Folder tree
  tree: {
    folder: "Folder",
    size: "Size",
    share: "Share",
    files: "Files",
    filesHere: (count: number) => `${n(count)} file${s(count)} directly in this folder`,
    partial: "partial",
    partialTip: "Some sub-folders could not be read (access denied)",
    zoom: "Zoom",
    zoomTip: "Zoom into this folder",
    show: "Show",
    showTip: "Show in Explorer",
  },

  // Clean up
  cleanup: {
    nothing: "Nothing to clean",
    measuring: "Measuring…",
    fileCount: (count: number) => `${n(count)} file${s(count)}`,
    recentKept: (count: number, size: string) => ` · ${n(count)} recent file${s(count)} (${size}) will be kept`,
    freedLine: (size: string, count: number) => `✓ Freed ${size} (${n(count)} file${s(count)})`,
    inUse: (count: number) => ` · ${n(count)} in use, skipped`,
    denied: (count: number) => ` · ${n(count)} need${count === 1 ? "s" : ""} administrator rights`,
    failed: (count: number) => ` · ${n(count)} could not be deleted`,
    freedTotal: (size: string) => `${size} freed`,
    skipped: (count: number) =>
      `${n(count)} file${s(count)} ${count === 1 ? "was" : "were"} skipped because ${count === 1 ? "it is" : "they are"} in use or protected — that is expected.`,
    allCleaned: "Everything selected was cleaned.",
    canBeFreed: (size: string) => `${size} can be freed`,
    footerHint: (files: number, places: number) =>
      `${n(files)} file${s(files)} in ${places} selected location${s(places)}. Files in use are never forced.`,
    cleaning: "Cleaning…",
    cleanUp: "Clean up",
    confirmTitle: (count: number) => `Delete ${n(count)} file${s(count)}?`,
    confirmBody: (size: string, names: string) =>
      `About ${size} from: ${names}. Deleted files do not go to the Recycle Bin and cannot be restored. Files that are in use will be left alone.`,
    deleteFiles: "Delete files",
  },

  // Desktop dialog and browser preview
  pickFolderTitle: "Choose a folder to analyze",
  preview: {
    pickFolder: "Folder to analyze (preview)",
    reveal: (path: string) => `Would show in Explorer:\n${path}`,
    verdictFull: (free: string) =>
      `Getting full — ${free} free. Keep at least 10–15% free so Windows can update and stay fast.`,
    verdictRoomy: (free: string) => `Plenty of room — ${free} free.`,
    userTemp: {
      name: "Your temporary files",
      description:
        "Leftovers from installers, updates and apps, in your personal Temp folder. Apps are supposed to delete them but often forget.",
      note: "Files modified in the last 24 hours are kept, in case an app is still using them.",
    },
    windowsTemp: {
      name: "Windows temporary files",
      description: "Temporary files created by Windows itself and by services.",
      note: "Most of these need administrator rights; run Vigil as administrator to include them.",
    },
    aspnetTemp: {
      name: "Temporary ASP.NET Files",
      description:
        "Compiled copies of ASP.NET web sites. They are rebuilt automatically the next time a site starts, which takes a few extra seconds.",
      note: "Files used by a running site (IIS, IIS Express, Visual Studio debugging) are locked and skipped. Stop them first to free more.",
    },
  },
};
