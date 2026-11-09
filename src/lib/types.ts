// Mirrors crates/vigil-core/src/model.rs (serialized in camelCase).
// Keep the two in sync when adding fields.

export interface MachineInfo {
  hostName: string;
  osName: string;
  cpuBrand: string;
  logicalCores: number;
  physicalCores: number | null;
}

export interface CpuStats {
  usage: number;
  perCore: number[];
}

export interface CommitStats {
  total: number;
  limit: number;
  peak: number;
  systemCache: number;
  kernelPaged: number;
  kernelNonpaged: number;
  handleCount: number;
  threadCount: number;
}

export interface MemoryStats {
  total: number;
  used: number;
  available: number;
  swapTotal: number;
  swapUsed: number;
  usedByApps: number;
  commit: CommitStats | null;
}

export interface ProcessInfo {
  pid: number;
  parentPid: number | null;
  name: string;
  /** Not in the live report: fetched with `source.processDetails` when an app is opened. */
  exe?: string | null;
  cpu: number;
  memory: number;
  virtualMemory: number;
  diskRead: number;
  diskWrite: number;
  runTimeSecs: number;
  workingSet: number;
  startedAt: number;
  /** Not in the live report, like `exe`. */
  commandLine?: string;
  net: NetUsage;
  depth: number;
}

export type Category =
  | "browser"
  | "communication"
  | "office"
  | "development"
  | "media"
  | "security"
  | "system"
  | "background"
  | "other";

export interface AppGroup {
  key: string;
  displayName: string;
  description: string | null;
  tip: string | null;
  category: Category;
  cpu: number;
  memory: number;
  virtualMemory: number;
  diskRead: number;
  diskWrite: number;
  net: NetUsage;
  processCount: number;
  summary: string;
  processes: ProcessInfo[];
}

export type Severity = "info" | "warning" | "critical";

export interface Insight {
  id: string;
  severity: Severity;
  title: string;
  detail: string;
  suggestion: string | null;
  appKey: string | null;
}

export type HealthStatus = "good" | "busy" | "strained";

export interface Health {
  status: HealthStatus;
  headline: string;
  subline: string;
}

/** Network use: bytes/s and open connections (see vigil-core `NetUsage`). */
export interface NetUsage {
  received: number;
  sent: number;
  connections: number;
}

/** Whole-PC traffic. `perApp` is false when only connections per app are known. */
export interface NetworkStats {
  received: number;
  sent: number;
  perApp: boolean;
}

export interface Report {
  timestampMs: number;
  uptimeSecs: number;
  machine: MachineInfo;
  cpu: CpuStats;
  memory: MemoryStats;
  network: NetworkStats;
  apps: AppGroup[];
  insights: Insight[];
  health: Health;
}

/** Path and command line of a process, asked for when its app is opened. */
export interface ProcessDetails {
  pid: number;
  exe: string | null;
  commandLine: string;
}
