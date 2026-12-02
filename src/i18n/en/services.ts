// Texts of the services area. English is the reference; fr/services.ts mirrors these keys.
export const services = {
  title: "Services",
  subtitle: "Programs that run in the background without a window — some from Windows, some installed by other software.",
  counts: (total: number, running: number, third: number) =>
    ` ${total} services, ${running} running, ${third} not from Microsoft.`,
  askAi: "Which can I turn off?",
  askAbout: (name: string) => `Ask AI about ${name}`,

  filters: {
    all: "All",
    running: "Running",
    stopped: "Stopped",
    auto: "Start with Windows",
    thirdParty: "Not from Microsoft",
    advice: "Worth reviewing",
    orphans: "Orphans",
  },
  risk: {
    essential: "Essential",
    careful: "Be careful",
    safe: "Safe to change",
    onDemand: "Start when needed",
  },
  /** How a service starts. */
  start: {
    automatic: "Automatic",
    automaticDelayed: "Automatic (delayed)",
    manual: "Manual",
    disabled: "Disabled",
    system: "System",
  },
  /** States reported by Windows; anything else is shown as is. */
  states: {
    Running: "Running",
    Stopped: "Stopped",
    Paused: "Paused",
    "Start Pending": "Starting",
    "Stop Pending": "Stopping",
    "Pause Pending": "Pausing",
    "Continue Pending": "Resuming",
  } as Record<string, string>,

  adminTitle: "Changing services needs administrator rights.",
  adminHint: "You can browse everything now. To start, stop or reconfigure services, restart Vigil as administrator.",
  restartAsAdmin: "Restart as administrator",
  search: "Find a service…",

  columns: { service: "Service", status: "Status", starts: "Starts", memory: "Memory" },
  reading: "Reading services…",
  noMatch: "No service matches.",
  thirdParty: "3rd party",

  facts: {
    name: "Name",
    runsAs: "Runs as",
    process: "Process",
    shared: " · shared with other services",
    notRunning: "Not running",
    program: "Program",
  },
  sharedMemoryNote: "* Memory of the shared host process, not of this service alone.",
  actions: {
    start: "Start",
    resume: "Resume",
    restart: "Restart",
    stop: "Stop",
    pause: "Pause",
  },
  starts: "Starts",
  working: "Working…",

  confirm: {
    stop: (name: string) => `Stop “${name}”?`,
    restart: (name: string) => `Restart “${name}”?`,
    disable: (name: string) => `Disable “${name}”?`,
    sharedProcess: "It shares a process with other Windows services; only this service is affected.",
    disableDetail: (tip: string | null) =>
      `It won't be able to start at all, even when something needs it. ${tip ?? "You can set it back to Manual at any time."}`,
    defaultDetail: "Apps relying on it may stop working until it runs again.",
    confirm: "Confirm",
  },

  orphan: "Orphan",
  orphanTip: "Orphan service: its program no longer exists.",
  /** Removing a service: uninstall its program, or delete the service itself. */
  removal: {
    title: "Remove",
    checking: "Checking what can be done…",
    needsAdmin: "Removing a service needs administrator rights.",
    refused: "Vigil won't remove this service",
    orphanText: (path: string) =>
      `Orphan service: its program no longer exists (${path}). Deleting it only removes a dead entry from Windows.`,
    orphanNoPath: "Orphan service: it doesn't say which program it runs. Deleting it only removes a dead entry from Windows.",
    uninstallText: (program: string, publisher: string | null) =>
      `This service belongs to ${program}${publisher ? ` (${publisher})` : ""}. Its own uninstaller removes the service properly, with the program's files.`,
    uninstall: (program: string) => `Uninstall ${program}…`,
    deleteText:
      "Deleting removes the service from Windows; the program's files stay where they are. Disabling it is reversible and usually enough.",
    delete: "Delete the service…",
    disableInstead: "Disable instead",
  },
  /** The confirmation before deleting or uninstalling. */
  removeDialog: {
    deleteTitle: (name: string) => `Delete the service “${name}”?`,
    uninstallTitle: (program: string) => `Uninstall ${program}?`,
    what: "What it is",
    publisher: "Publisher",
    signature: "Signature",
    signedBy: (who: string) => `Signed by ${who}`,
    unsigned: "Not signed",
    invalid: "Invalid signature",
    unknown: "Not checked",
    program: "Program",
    missing: " — missing",
    state: "State",
    running: "Running: it will be stopped first",
    stopped: "Stopped",
    consequences: "What happens",
    deleteOrphan:
      "Windows forgets this service. Nothing else changes: its program is already gone.",
    deleteFull:
      "Windows stops and forgets this service. Whatever relies on it stops working; its program stays on the disk. If Windows still holds it, it disappears at the next restart.",
    uninstallBody: (program: string) =>
      `Vigil opens the uninstaller of ${program}; Windows may ask for administrator consent. Follow its steps: it removes the program, its files and its service.`,
    saferTitle: "Safer: disable it",
    saferBody: "A disabled service can't start, and you can switch it back on at any time.",
    backup: "Before deleting, Vigil saves the service's configuration so you can restore it from this view.",
    typeToConfirm: (name: string) => `Type ${name} to confirm`,
    confirmDelete: "Delete",
    confirmUninstall: "Open the uninstaller",
  },
  deleted: {
    title: "Deleted services",
    hint: "Vigil kept their configuration. Restoring needs administrator rights, then a restart.",
    when: (date: string) => `Deleted ${date}`,
    pending: "Removed at the next restart",
    restore: "Restore",
    forget: "Forget",
    gone: "The program is gone: restoring the service would be pointless.",
    needsAdmin: "Needs administrator rights.",
  },

  // Browser preview only (the desktop app gets these from Windows and Vigil's engine)
  preview: {
    removal: {
      essential: "This service is essential to Windows: Vigil will never remove it.",
      windows: "It is part of Windows itself (its program lives in the Windows folder or is signed by Microsoft Windows). Disable it instead if you don't need it.",
      agent: "It belongs to a security or management agent: it protects your PC or is managed by your IT department. Ask them if it bothers you.",
      deleted: "Service deleted.",
      restored: "Restored. Restart the PC so Windows loads the service again.",
      uninstallOpened: (program: string) => `The uninstaller of ${program} is open: follow its steps.`,
    },
    adminAlert: "Preview: Windows would ask for administrator consent.",
    stopped: "Stopped.",
    started: "Started.",
    startTypeSet: (label: string) => `Start type set to ${label}.`,
    advice: {
      sql: {
        summary: "A database server. It reserves memory even when you are not using it.",
        tip: "On a workstation, set it to Manual and start it when you need it — that frees memory the rest of the time.",
      },
      docker: {
        summary: "Docker Desktop's background service.",
        tip: "Set to Manual if you don't use containers every day.",
      },
      search: {
        summary: "Windows Search indexer: makes searching files fast, and is busy after many files change.",
        tip: "If you never search your files from Start or Explorer, setting it to Manual saves processor and disk activity.",
      },
      sysmain: {
        summary: "SysMain (formerly Superfetch) preloads the apps you use most into memory.",
        tip: "Useful on hard drives; on a fast SSD it brings little. Set to Manual if you see heavy disk use from it.",
      },
      spooler: {
        summary: "Print Spooler: manages printing.",
        tip: "If you never print, Disabled is fine — and it closes a common attack path.",
      },
      telemetry: {
        summary: "Sends diagnostic and usage data to Microsoft (telemetry).",
        tip: "Can be disabled on a personal PC. On a work PC, IT may manage it.",
      },
      updater: {
        summary: "Keeps an app up to date in the background.",
        tip: "Manual is fine: the app still updates itself when you open it.",
      },
      windowsUpdate: {
        summary: "Windows Update: downloads and installs updates.",
        tip: "Keep it on Manual (Windows' default). Disabling it stops security updates.",
      },
      audio: {
        summary: "Windows audio.",
        tip: "Stopping it cuts all sound; restarting it often fixes audio glitches.",
      },
      core: {
        summary: "A core part of Windows (security, networking, sign-in or the system itself).",
        tip: "Leave it as it is. Vigil won't stop or disable it.",
      },
      xbox: {
        summary: "Xbox services for games and controllers.",
        tip: "Disable them on a work PC with no games.",
      },
    },
  },
};
