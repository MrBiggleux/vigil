// Windows services (src-tauri/src/services.rs → vigil-core/src/services.rs).

import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "./backend";

export type StartType = "automatic" | "automaticDelayed" | "manual" | "disabled" | "system";
export type ServiceAction = "start" | "stop" | "restart" | "pause" | "resume";
export type Risk = "essential" | "careful" | "safe" | "onDemand";

export interface ServiceRow {
  name: string;
  displayName: string;
  description: string;
  state: string;
  startType: StartType;
  account: string;
  binaryPath: string;
  pid: number;
  canStop: boolean;
  canPause: boolean;
  sharedProcess: boolean;
  thirdParty: boolean;
  advice: { summary: string; risk: Risk; tip: string } | null;
  memory: number;
  cpu: number;
}

export interface ServicesView {
  services: ServiceRow[];
  elevated: boolean;
}

export const START_LABELS: Record<StartType, string> = {
  automatic: "Automatic",
  automaticDelayed: "Automatic (delayed)",
  manual: "Manual",
  disabled: "Disabled",
  system: "System",
};

export const servicesApi = {
  list: (): Promise<ServicesView> => (isDesktop ? invoke("services_list") : preview.list()),
  control: (s: ServiceRow, action: ServiceAction): Promise<string> =>
    isDesktop ? invoke("service_control", { name: s.name, display: s.displayName, action }) : preview.control(s, action),
  setStart: (s: ServiceRow, start: StartType): Promise<string> =>
    isDesktop ? invoke("service_set_start", { name: s.name, display: s.displayName, start }) : preview.setStart(s, start),
  relaunchAsAdmin: (): Promise<void> =>
    isDesktop ? invoke("relaunch_as_admin") : Promise.resolve(void window.alert("Preview: Windows would ask for administrator consent.")),
};

// ---------- Preview ----------

const MB = 1024 * 1024;
const svc = (
  name: string,
  displayName: string,
  state: string,
  startType: StartType,
  extra: Partial<ServiceRow> = {},
): ServiceRow => ({
  name,
  displayName,
  description: "",
  state,
  startType,
  account: "LocalSystem",
  binaryPath: `C:\\Windows\\system32\\svchost.exe -k netsvcs -p`,
  pid: state === "Running" ? 1000 + name.length * 37 : 0,
  canStop: state === "Running",
  canPause: false,
  sharedProcess: true,
  thirdParty: false,
  advice: null,
  memory: 0,
  cpu: 0,
  ...extra,
});

const data: ServiceRow[] = [
  svc("MSSQLSERVER", "SQL Server (MSSQLSERVER)", "Running", "automatic", {
    description: "Provides storage, processing and controlled access of data, and rapid transaction processing.",
    binaryPath: '"C:\\Program Files\\Microsoft SQL Server\\MSSQL16.MSSQLSERVER\\MSSQL\\Binn\\sqlservr.exe" -sMSSQLSERVER',
    account: "NT Service\\MSSQLSERVER", sharedProcess: false, thirdParty: true, memory: 1.9 * 1024 * MB, cpu: 0.4,
    advice: { risk: "onDemand", summary: "A database server. It reserves memory even when you are not using it.", tip: "On a workstation, set it to Manual and start it when you need it — that frees memory the rest of the time." },
  }),
  svc("com.docker.service", "Docker Desktop Service", "Running", "automatic", {
    binaryPath: '"C:\\Program Files\\Docker\\Docker\\com.docker.service"', sharedProcess: false, thirdParty: true, memory: 48 * MB,
    advice: { risk: "onDemand", summary: "Docker Desktop's background service.", tip: "Set to Manual if you don't use containers every day." },
  }),
  svc("WSearch", "Windows Search", "Running", "automaticDelayed", {
    description: "Provides content indexing, property caching, and search results for files, e-mail, and other content.",
    binaryPath: "C:\\Windows\\system32\\SearchIndexer.exe /Embedding", sharedProcess: false, memory: 62 * MB, cpu: 1.2,
    advice: { risk: "safe", summary: "Windows Search indexer: makes searching files fast, and is busy after many files change.", tip: "If you never search your files from Start or Explorer, setting it to Manual saves processor and disk activity." },
  }),
  svc("SysMain", "SysMain", "Running", "automatic", {
    description: "Maintains and improves system performance over time.", memory: 34 * MB,
    advice: { risk: "safe", summary: "SysMain (formerly Superfetch) preloads the apps you use most into memory.", tip: "Useful on hard drives; on a fast SSD it brings little. Set to Manual if you see heavy disk use from it." },
  }),
  svc("Spooler", "Print Spooler", "Running", "automatic", {
    description: "This service spools print jobs and handles interaction with the printer.", binaryPath: "C:\\Windows\\System32\\spoolsv.exe", sharedProcess: false, memory: 9 * MB,
    advice: { risk: "safe", summary: "Print Spooler: manages printing.", tip: "If you never print, Disabled is fine — and it closes a common attack path." },
  }),
  svc("DiagTrack", "Connected User Experiences and Telemetry", "Running", "automatic", {
    memory: 21 * MB,
    advice: { risk: "safe", summary: "Sends diagnostic and usage data to Microsoft (telemetry).", tip: "Can be disabled on a personal PC. On a work PC, IT may manage it." },
  }),
  svc("gupdate", "Google Update Service (gupdate)", "Stopped", "automaticDelayed", {
    binaryPath: '"C:\\Program Files (x86)\\Google\\Update\\GoogleUpdate.exe" /svc', thirdParty: true, sharedProcess: false,
    advice: { risk: "safe", summary: "Keeps an app up to date in the background.", tip: "Manual is fine: the app still updates itself when you open it." },
  }),
  svc("wuauserv", "Windows Update", "Running", "manual", {
    description: "Enables the detection, download, and installation of updates for Windows and other programs.", memory: 27 * MB,
    advice: { risk: "careful", summary: "Windows Update: downloads and installs updates.", tip: "Keep it on Manual (Windows' default). Disabling it stops security updates." },
  }),
  svc("AudioSrv", "Windows Audio", "Running", "automatic", {
    memory: 12 * MB,
    advice: { risk: "careful", summary: "Windows audio.", tip: "Stopping it cuts all sound; restarting it often fixes audio glitches." },
  }),
  svc("RpcSs", "Remote Procedure Call (RPC)", "Running", "automatic", {
    canStop: false, memory: 14 * MB,
    advice: { risk: "essential", summary: "A core part of Windows (security, networking, sign-in or the system itself).", tip: "Leave it as it is. Vigil won't stop or disable it." },
  }),
  svc("XblGameSave", "Xbox Live Game Save", "Stopped", "manual", {
    advice: { risk: "safe", summary: "Xbox services for games and controllers.", tip: "Disable them on a work PC with no games." },
  }),
  svc("CorporateAgentSvc", "Contoso Endpoint Agent", "Running", "automatic", {
    binaryPath: '"C:\\Program Files\\Contoso\\Agent\\agentsvc.exe"', thirdParty: true, sharedProcess: false, memory: 140 * MB, cpu: 0.8,
    description: "Contoso endpoint compliance and inventory agent.",
  }),
];

const preview = {
  async list(): Promise<ServicesView> {
    await new Promise((r) => setTimeout(r, 300));
    return { services: data.map((s) => ({ ...s })), elevated: false };
  },
  async control(s: ServiceRow, action: ServiceAction): Promise<string> {
    await new Promise((r) => setTimeout(r, 600));
    const row = data.find((d) => d.name === s.name)!;
    row.state = action === "stop" ? "Stopped" : action === "pause" ? "Paused" : "Running";
    return action === "stop" ? "Stopped." : "Started.";
  },
  async setStart(s: ServiceRow, start: StartType): Promise<string> {
    data.find((d) => d.name === s.name)!.startType = start;
    return `Start type set to ${START_LABELS[start]}.`;
  },
};
