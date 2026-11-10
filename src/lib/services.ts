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
  /** Its program no longer exists. */
  orphan: boolean;
}

export type RemovalPlan = "uninstall" | "delete" | "refused";
export type SignState = "signed" | "unsigned" | "invalid" | "unknown";

/** What Vigil may do to remove a service (decided in vigil-core/src/service_removal.rs). */
export interface RemovalInfo {
  name: string;
  displayName: string;
  plan: RemovalPlan;
  orphan: boolean;
  refusal: string | null;
  typedConfirmation: boolean;
  binary: string | null;
  binaryExists: boolean;
  signState: SignState;
  signer: string | null;
  program: string | null;
  publisher: string | null;
  dependents: string[];
  running: boolean;
  account: string;
  description: string;
  elevated: boolean;
}

export interface DeletedResult {
  backup: string;
  pendingReboot: boolean;
  message: string;
}

/** A deleted service whose configuration Vigil kept. */
export interface ServiceBackup {
  id: string;
  name: string;
  displayName: string;
  imagePath: string;
  binary: string | null;
  start: number;
  account: string;
  description: string;
  deletedMs: number;
  pendingReboot: boolean;
  binaryExists: boolean;
  regFile: string;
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
  removalInfo: (name: string): Promise<RemovalInfo> =>
    isDesktop ? invoke("service_removal_info", { name }) : preview.removalInfo(name),
  remove: (s: ServiceRow, typed: string): Promise<DeletedResult> =>
    isDesktop ? invoke("service_delete", { name: s.name, display: s.displayName, typed }) : preview.remove(s),
  uninstall: (s: ServiceRow): Promise<string> =>
    isDesktop ? invoke("service_uninstall", { name: s.name, display: s.displayName }) : preview.uninstall(s),
  backups: (): Promise<ServiceBackup[]> => (isDesktop ? invoke("service_backups") : preview.backups()),
  restore: (id: string): Promise<string> => (isDesktop ? invoke("service_restore", { id }) : preview.restore(id)),
  forgetBackup: (id: string): Promise<void> =>
    isDesktop ? invoke("service_forget_backup", { id }) : preview.forgetBackup(id),
  relaunchAsAdmin: (): Promise<void> =>
    isDesktop
      ? invoke("relaunch_as_admin")
      : Promise.resolve(void window.alert(getT().services.preview.adminAlert)).then(() => {
          previewElevated = true;
        }),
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
  orphan: false,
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
  svc("OldVpnSvc", "OldVPN Connection Service", "Stopped", "automatic", {
    binaryPath: '"C:\\Program Files\\OldVPN\\vpnsvc.exe" -service', thirdParty: true, sharedProcess: false, orphan: true,
    description: "Keeps the OldVPN tunnel available.",
  }),
  svc("HPPrintHelper", "HP Print Helper", "Stopped", "manual", {
    binaryPath: "C:\\Program Files (x86)\\HP\\PrintHelper\\hpph.exe", thirdParty: true, sharedProcess: false, orphan: true,
  }),
  svc("CSFalconService", "CrowdStrike Falcon Sensor Service", "Running", "automatic", {
    binaryPath: '"C:\\Program Files\\CrowdStrike\\CSFalconService.exe"', thirdParty: true, sharedProcess: false, memory: 96 * MB, cpu: 0.6,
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

/** What vigil-core would decide for the preview services. */
function previewRemoval(s: ServiceRow): RemovalInfo {
  const t = getT().services.preview.removal;
  const quoted = s.binaryPath.match(/^"([^"]+)"/)?.[1] ?? s.binaryPath.split(" -")[0];
  const base: RemovalInfo = {
    name: s.name, displayName: s.displayName, plan: "delete", orphan: s.orphan, refusal: null,
    typedConfirmation: !s.orphan, binary: quoted, binaryExists: !s.orphan, signState: s.orphan ? "unknown" : "signed",
    signer: null, program: null, publisher: null, dependents: [], running: s.state === "Running",
    account: s.account, description: s.description, elevated: previewElevated,
  };
  if (s.advice?.risk === "essential") return { ...base, plan: "refused", refusal: t.essential, typedConfirmation: false };
  if (!s.thirdParty) return { ...base, plan: "refused", refusal: t.windows, typedConfirmation: false, signer: "Microsoft Windows" };
  if (s.name === "CSFalconService" || s.name === "CorporateAgentSvc")
    return { ...base, plan: "refused", refusal: t.agent, typedConfirmation: false, signer: s.name === "CSFalconService" ? "CrowdStrike, Inc." : "Contoso Ltd." };
  const owners: Record<string, [string, string]> = {
    "com.docker.service": ["Docker Desktop", "Docker Inc."],
    MSSQLSERVER: ["Microsoft SQL Server 2022", "Microsoft Corporation"],
  };
  const owner = owners[s.name];
  if (owner) return { ...base, plan: "uninstall", typedConfirmation: false, program: owner[0], publisher: owner[1], signer: owner[1] };
  if (s.name === "gupdate") return { ...base, signer: "Google LLC", publisher: "Google LLC" };
  return base;
}

// The preview runs "as administrator" after a click on Restart as administrator.
let previewElevated = false;

const previewBackups: ServiceBackup[] = [
  {
    id: "TeamViewer-1762300000000", name: "TeamViewer", displayName: "TeamViewer", imagePath: '"C:\\Program Files\\TeamViewer\\TeamViewer_Service.exe"',
    binary: "C:\\Program Files\\TeamViewer\\TeamViewer_Service.exe", start: 2, account: "LocalSystem", description: "TeamViewer Remote Software",
    deletedMs: Date.now() - 3 * 86_400_000, pendingReboot: false, binaryExists: true, regFile: "",
  },
  {
    id: "AdobeARMservice-1762100000000", name: "AdobeARMservice", displayName: "Adobe Acrobat Update Service", imagePath: '"C:\\Program Files (x86)\\Common Files\\Adobe\\ARM\\1.0\\armsvc.exe"',
    binary: "C:\\Program Files (x86)\\Common Files\\Adobe\\ARM\\1.0\\armsvc.exe", start: 2, account: "LocalSystem", description: "",
    deletedMs: Date.now() - 9 * 86_400_000, pendingReboot: false, binaryExists: false, regFile: "",
  },
];

const preview = {
  async list(): Promise<ServicesView> {
    await new Promise((r) => setTimeout(r, 300));
    const t = getT().services.preview.advice;
    const services = data.map((s): ServiceRow => {
      const a = ADVICE[s.name];
      return { ...s, advice: a ? { risk: a[0], ...t[a[1]] } : null };
    });
    return { services, elevated: previewElevated };
  },
  async removalInfo(name: string): Promise<RemovalInfo> {
    await new Promise((r) => setTimeout(r, 350));
    const s = data.find((d) => d.name === name);
    if (!s) throw new Error(name);
    return previewRemoval(s);
  },
  async remove(s: ServiceRow): Promise<DeletedResult> {
    await new Promise((r) => setTimeout(r, 900));
    const i = data.findIndex((d) => d.name === s.name);
    if (i >= 0) data.splice(i, 1);
    previewBackups.unshift({
      id: `${s.name}-${Date.now()}`, name: s.name, displayName: s.displayName, imagePath: s.binaryPath, binary: s.binaryPath,
      start: 2, account: s.account, description: s.description, deletedMs: Date.now(), pendingReboot: false, binaryExists: !s.orphan, regFile: "",
    });
    return { backup: "C:\\Users\\…\\AppData\\Roaming\\Vigil\\deleted-services", pendingReboot: false, message: getT().services.preview.removal.deleted };
  },
  async uninstall(s: ServiceRow): Promise<string> {
    await new Promise((r) => setTimeout(r, 500));
    return getT().services.preview.removal.uninstallOpened(previewRemoval(s).program ?? s.displayName);
  },
  async backups(): Promise<ServiceBackup[]> {
    return previewBackups.map((b) => ({ ...b }));
  },
  async restore(id: string): Promise<string> {
    await new Promise((r) => setTimeout(r, 600));
    const i = previewBackups.findIndex((b) => b.id === id);
    if (i >= 0) previewBackups.splice(i, 1);
    return getT().services.preview.removal.restored;
  },
  async forgetBackup(id: string): Promise<void> {
    const i = previewBackups.findIndex((b) => b.id === id);
    if (i >= 0) previewBackups.splice(i, 1);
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
