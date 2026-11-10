// Texts of the activity area. English is the reference; fr/activity.ts mirrors these keys.
export const activity = {
  title: "Activity",
  intro:
    "What happened on your PC — problems, when they went away, and what you did about them. Vigil keeps watching from the tray, so nothing is missed while you are away.",
  clear: "Clear history",
  filters: {
    all: "Everything",
    alerts: "Problems",
    resolved: "Back to normal",
    updates: "Installed apps",
    services: "Services",
    actions: "Your actions & AI",
  },
  empty: "Nothing to report",
  showMore: (n: number) => `Show ${n} older ${n === 1 ? "event" : "events"}`,
  emptyText: "Vigil records an event when something lasts long enough to matter.",
  ago: {
    justNow: "just now",
    hours: (h: number) => `${h} h ago`,
    days: (d: number) => `${d} d ago`,
  },
  notify: {
    title: "Notifications",
    system: "Windows notifications",
    systemHint: "Pop up in the corner of the screen and stay in the notification centre.",
    about: "Notify me about",
    levels: { critical: "Only serious problems", warning: "Problems", info: "Everything" },
    resolved: "When things go back to normal",
    resolvedHint: "So you know you can stop worrying.",
    background: "Only when Vigil is in the background",
    backgroundHint: "While you are looking at Vigil, alerts appear inside the app instead.",
    test: "Send a test notification",
    footer:
      "Vigil waits until a problem lasts at least 10 seconds before telling you, and won't repeat the same alert within 15 minutes.",
    previewAlert: "Preview mode: the desktop app shows a Windows notification here.",
  },
  /** Preview events (src/lib/activity.ts), shown when the UI runs in a browser. */
  preview: {
    elsewhere:
      "Done without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool.",
    cleaned: { title: "Cleaned up 3.6 GB", body: "16,014 files deleted. 30 were in use or protected and were left alone." },
    driveFull: {
      title: "Drive C: is almost full",
      body: "Getting full — 21.4 GB free. Keep at least 10–15% free so Windows can update and stay fast.",
    },
    defender: {
      title: "Microsoft Defender Antivirus keeps the processor busy",
      body: "It has used 41% of the processor on average for the last 60 seconds.\n\nIf it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning.",
    },
    defenderResolved: {
      title: "Resolved: Microsoft Defender Antivirus keeps the processor busy",
      body: "This is no longer happening.",
    },
    memoryFull: {
      title: "Memory is almost full",
      body: "15.1 GB of your 16.0 GB of memory is in use (94%).\n\nClose what you are not using. The biggest right now: Virtual machines (WSL / Docker) (3.1 GB) and Google Chrome (2.6 GB).",
    },
    ended: { title: "Ended Docker Desktop.exe (8120)", body: "4 process(es) ended." },
    ai: {
      title: "AI analysis ready",
      body: "Memory is the bottleneck: WSL/Docker and Chrome hold more than a third of your RAM…",
    },
    normal: { title: "Your PC is back to normal", body: "2.7 GB of memory is free and the processor is lightly loaded." },
    chrome: { title: "Google Chrome was updated to 131.0.6778.109", body: "Was 131.0.6778.86." },
    obs: { title: "OBS Studio was installed", body: "Version 31.0.0, by OBS Project." },
    zoom: { title: "Zoom Workplace was uninstalled", body: "It was on version 6.2.11." },
    threeApps: { title: "3 apps were updated" },
    teams: {
      title: "Microsoft Teams holds 2.1 GB of memory",
      body: "That is about a seventh of your RAM, spread over 9 processes.\n\nFully quitting and restarting Teams once a day releases memory it no longer needs.",
    },
  },
};
