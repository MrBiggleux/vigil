// Texts of the updates area. English is the reference; fr/updates.ts mirrors these keys.
const s = (v: number) => (v === 1 ? "" : "s");

export const updates = {
  title: "Updates",
  summary: (updates: number, apps: number, ago: string) =>
    `${updates} update${s(updates)} available among ${apps} app${s(apps)} · checked ${ago}`,
  checkingInstalled: "Checking what is installed…",
  askAi: "Which updates matter?",
  settings: "Settings",
  settingsTip: "Background checks, sources, downloaded installers",
  checking: "Checking…",
  checkNow: "Check now",
  updatingProgress: (current: number, total: number) => `Updating ${current}/${total}…`,
  updateAll: (n: number) => `Update all (${n})`,
  updatingApp: "Updating",

  tabs: {
    updates: (n: number) => `Updates (${n})`,
    all: (n: number) => `All apps (${n})`,
    held: (n: number) => `Pinned & ignored (${n})`,
    downloaded: (n: number) => `Downloaded (${n})`,
    downloadedTip: "Installers downloaded for updates that can't run silently",
  },
  search: "Find an app…",

  // List
  asking: "Asking winget and Chocolatey what is installed… (this takes a few seconds)",
  upToDate: "Everything is up to date",
  nothingHere: "Nothing here",
  upToDateHint: "Vigil checks again in the background and tells you when something new arrives.",
  alsoIn: (managers: string) => ` (also in ${managers})`,
  staysOn: (major: string) => `Stays on ${major}.x`,
  ignored: "Ignored",
  starting: "Starting…",
  updated: "Updated",
  failed: "Failed",
  wizardOpened: "Wizard opened",
  useWizard: "Use its wizard",
  useWizardTip: "Some installers can't run silently: open the app's own setup wizard instead",
  update: "Update",
  gettingInstaller: "Getting the installer…",
  installerOpened: "Installer opened — finish it in its window, then press Check now.",

  // Downloaded tab
  downloadedHintBefore:
    "Some apps can't be updated silently: their installer needs you to click through it. Run it from here, finish it in its window, then ",
  checkingLower: "checking…",
  checkAgain: "check again",
  downloadedHintAfter: ".",
  noInstallers: "No installers downloaded",
  noInstallersHint: "Open an app in Updates and choose “Install with its own wizard” or “Download only”.",
  runInstaller: "Run installer",
  openDownloadFolder: "Open download folder",

  // Detail panel
  detail: {
    close: "Close",
    installed: "Installed",
    unknown: "Unknown",
    available: "Available",
    upToDate: "Up to date",
    managedBy: "Managed by",
    package: "Package",
    rule: "Updates for this app",
    alwaysLatest: "Always latest",
    stayOn: (major: string) => `Stay on ${major}.x`,
    ignore: "Ignore",
    ruleMajor: "Only updates within this major version are offered — useful for long-term-support releases.",
    ruleIgnore: "Vigil won't offer or announce updates for this app.",
    ruleLatest: "Vigil offers every new version.",
    noNewerInMajor: (major: string, available: string) =>
      `No newer ${major}.x build is available. ${available} is a new major version.`,
    updateWithin: (major: string) => `Update within ${major}.x`,
    updateTo: (version: string | null) => (version ? `Update to ${version}` : "Update to the latest version"),
    wizardTip:
      "Some installers ask for confirmation or can't run silently. Open its own setup wizard instead and click through it.",
    installWithWizard: "Install with its own wizard",
    chooseVersion: "Choose a specific version…",
    latest: "Latest",
    installVersion: "Install this version",
    noOlderVersions: "This package manager doesn't list older versions.",
    installer: "Installer",
    installerHint: "For apps that can't update silently: Vigil gets the installer and opens it, and you finish it in its window.",
    runDownloaded: "Run the downloaded installer",
    downloadOnly: "Download only",
    downloading: "Downloading…",
    downloaded: "Download: done",
    loadingDetails: "Loading details…",
  },

  // Settings dialog
  settingsPanel: {
    background: "Background checks",
    checkInBackground: "Check for updates in the background",
    checkInBackgroundHint: "Even while Vigil sits in the tray.",
    minutes: (m: number) => `${m} min`,
    hours: (h: number) => `${h} h`,
    notify: "Tell me about new updates",
    notifyHint: "Once per new version, in Activity and as a notification.",
    sources: "Sources",
    installedHere: "Installed on this PC",
    notInstalled: "Not installed",
    downloadedInstallers: "Downloaded installers",
    filesAndSize: (files: number, size: string) => `${files} file${s(files)} · ${size}`,
    openFolder: "Open folder",
    emptyIt: "Empty it",
    freed: (size: string) => `Freed ${size}`,
  },

  // Browser preview only (the desktop app shows what winget and Chocolatey say)
  preview: {
    upgradeLines: [
      "Found package",
      "Downloading 12 %",
      "Downloading 64 %",
      "Downloading 100 %",
      "Starting package install…",
      "Successfully installed",
    ],
    publisher: "Publisher",
    description: "Description",
    descriptionValue: (name: string) => `${name} — a popular application.`,
    homepage: "Homepage",
    license: "License",
    licenseValue: "Proprietary",
  },
};
