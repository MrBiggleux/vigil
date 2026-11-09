// Windows services (src-tauri/src/services.rs → vigil-core/src/services.rs).

import { invoke } from "@tauri-apps/api/core";
import { getT, type Messages } from "../i18n";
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

/** A Windows state ("Running", "Stopped"…) in the current language; unknown ones as is. */
export const stateLabel = (t: Messages, state: string) => t.services.states[state] ?? state;

export const servicesApi = {
  list: (): Promise<ServicesView> => (isDesktop ? invoke("services_list") : preview.list()),
  control: (s: ServiceRow, action: ServiceAction): Promise<string> =>
    isDesktop ? invoke("service_control", { name: s.name, display: s.displayName, action }) : preview.control(s, action),
  setStart: (s: ServiceRow, start: StartType): Promise<string> =>
    isDesktop ? invoke("service_set_start", { name: s.name, display: s.displayName, start }) : preview.setStart(s, start),
  relaunchAsAdmin: (): Promise<void> =>
    isDesktop ? invoke("relaunch_as_admin") : Promise.resolve(void window.alert(getT().services.preview.adminAlert)),
};

// ---------- Preview ----------

type AdviceKey = keyof Messages["services"]["preview"]["advice"];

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
  }),
  svc("com.docker.service", "Docker Desktop Service", "Running", "automatic", {
    binaryPath: '"C:\\Program Files\\Docker\\Docker\\com.docker.service"', sharedProcess: false, thirdParty: true, memory: 48 * MB,
  }),
  svc("WSearch", "Windows Search", "Running", "automaticDelayed", {
    description: "Provides content indexing, property caching, and search results for files, e-mail, and other content.",
    binaryPath: "C:\\Windows\\system32\\SearchIndexer.exe /Embedding", sharedProcess: false, memory: 62 * MB, cpu: 1.2,
  }),
  svc("SysMain", "SysMain", "Running", "automatic", {
    description: "Maintains and improves system performance over time.", memory: 34 * MB,
  }),
  svc("Spooler", "Print Spooler", "Running", "automatic", {
    description: "This service spools print jobs and handles interaction with the printer.", binaryPath: "C:\\Windows\\System32\\spoolsv.exe", sharedProcess: false, memory: 9 * MB,
  }),
  svc("DiagTrack", "Connected User Experiences and Telemetry", "Running", "automatic", {
    memory: 21 * MB,
  }),
  svc("gupdate", "Google Update Service (gupdate)", "Stopped", "automaticDelayed", {
    binaryPath: '"C:\\Program Files (x86)\\Google\\Update\\GoogleUpdate.exe" /svc', thirdParty: true, sharedProcess: false,
  }),
  svc("wuauserv", "Windows Update", "Running", "manual", {
    description: "Enables the detection, download, and installation of updates for Windows and other programs.", memory: 27 * MB,
  }),
  svc("AudioSrv", "Windows Audio", "Running", "automatic", {
    memory: 12 * MB,
  }),
  svc("RpcSs", "Remote Procedure Call (RPC)", "Running", "automatic", {
    canStop: false, memory: 14 * MB,
  }),
  svc("XblGameSave", "Xbox Live Game Save", "Stopped", "manual", {
  }),
  svc("CorporateAgentSvc", "Contoso Endpoint Agent", "Running", "automatic", {
    binaryPath: '"C:\\Program Files\\Contoso\\Agent\\agentsvc.exe"', thirdParty: true, sharedProcess: false, memory: 140 * MB, cpu: 0.8,
    description: "Contoso endpoint compliance and inventory agent.",
  }),
];

const ADVICE: Record<string, [Risk, AdviceKey]> = {
  MSSQLSERVER: ["onDemand", "sql"],
  "com.docker.service": ["onDemand", "docker"],
  WSearch: ["safe", "search"],
  SysMain: ["safe", "sysmain"],
  Spooler: ["safe", "spooler"],
  DiagTrack: ["safe", "telemetry"],
  gupdate: ["safe", "updater"],
  wuauserv: ["careful", "windowsUpdate"],
  AudioSrv: ["careful", "audio"],
  RpcSs: ["essential", "core"],
  XblGameSave: ["safe", "xbox"],
};

const preview = {
  async list(): Promise<ServicesView> {
    await new Promise((r) => setTimeout(r, 300));
    const t = getT().services.preview.advice;
    const services = data.map((s): ServiceRow => {
      const a = ADVICE[s.name];
      return { ...s, advice: a ? { risk: a[0], ...t[a[1]] } : null };
    });
    return { services, elevated: false };
  },
  async control(s: ServiceRow, action: ServiceAction): Promise<string> {
    await new Promise((r) => setTimeout(r, 600));
    const row = data.find((d) => d.name === s.name)!;
    row.state = action === "stop" ? "Stopped" : action === "pause" ? "Paused" : "Running";
    return action === "stop" ? getT().services.preview.stopped : getT().services.preview.started;
  },
  async setStart(s: ServiceRow, start: StartType): Promise<string> {
    data.find((d) => d.name === s.name)!.startType = start;
    const t = getT().services;
    return t.preview.startTypeSet(t.start[start]);
  },
};
