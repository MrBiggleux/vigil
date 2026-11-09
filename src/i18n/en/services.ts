// Texts of the services area. English is the reference; fr/services.ts mirrors these keys.
export const services = {
  title: "Services",
  subtitle: "Programs that run in the background without a window — some from Windows, some installed by other software.",
  counts: (total: number, running: number, third: number) =>
    ` ${total} services, ${running} running, ${third} not from Microsoft.`,
  askAi: "Which can I turn off?",

  filters: {
    all: "All",
    running: "Running",
    stopped: "Stopped",
    auto: "Start with Windows",
    thirdParty: "Not from Microsoft",
    advice: "Worth reviewing",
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

  // Browser preview only (the desktop app gets these from Windows and Vigil's engine)
  preview: {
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
