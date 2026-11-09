// Storage: drive list, TreeSize-like scan and clean-up. Talks to
// src-tauri/src/storage.rs, with a simulated drive for browser preview.

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isDesktop } from "./backend";

export interface VolumeInfo {
  name: string;
  mountPoint: string;
  fileSystem: string;
  kind: string;
  removable: boolean;
  total: number;
  available: number;
  verdict: string;
}

export interface DirView {
  id: number;
  name: string;
  path: string;
  size: number;
  files: number;
  dirs: number;
  ownSize: number;
  ownFiles: number;
  hasChildren: boolean;
  incomplete: boolean;
}

export interface FileEntry {
  size: number;
  path: string;
}

export interface ScanProgress {
  files: number;
  dirs: number;
  bytes: number;
  inaccessible: number;
  current: string;
}

export interface ScanSummary {
  root: DirView;
  inaccessible: number;
  durationMs: number;
  cancelled: boolean;
}

export interface CleanupTarget {
  id: string;
  name: string;
  description: string;
  note: string | null;
  paths: string[];
  minAgeHours: number;
}

export interface CleanupEstimate {
  id: string;
  files: number;
  bytes: number;
  recentFiles: number;
  recentBytes: number;
}

export interface CleanupResult {
  id: string;
  deletedFiles: number;
  freedBytes: number;
  removedDirs: number;
  inUse: number;
  denied: number;
  failed: number;
}

export interface StorageService {
  volumes(): Promise<VolumeInfo[]>;
  pickFolder(): Promise<string | null>;
  startScan(path: string): Promise<void>;
  cancelScan(): Promise<void>;
  onProgress(cb: (p: ScanProgress) => void): () => void;
  onDone(cb: (s: ScanSummary) => void): () => void;
  children(id: number): Promise<DirView[]>;
  ancestors(id: number): Promise<DirView[]>;
  largestFiles(): Promise<FileEntry[]>;
  reveal(path: string): Promise<void>;
  cleanupTargets(): Promise<CleanupTarget[]>;
  cleanupEstimate(id: string): Promise<CleanupEstimate>;
  cleanupRun(ids: string[], onProgress: (r: CleanupResult) => void): Promise<CleanupResult[]>;
}

function subscribe<T>(event: string, cb: (payload: T) => void) {
  let unlisten: (() => void) | null = null;
  let cancelled = false;
  listen<T>(event, (e) => cb(e.payload)).then((fn) => (cancelled ? fn() : (unlisten = fn)));
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

class TauriStorage implements StorageService {
  volumes = () => invoke<VolumeInfo[]>("disk_volumes");
  async pickFolder() {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, title: "Choose a folder to analyze" });
    return typeof picked === "string" ? picked : null;
  }
  startScan = (path: string) => invoke<void>("disk_scan_start", { path });
  cancelScan = () => invoke<void>("disk_scan_cancel");
  onProgress = (cb: (p: ScanProgress) => void) => subscribe("disk-scan-progress", cb);
  onDone = (cb: (s: ScanSummary) => void) => subscribe("disk-scan-done", cb);
  children = (id: number) => invoke<DirView[]>("disk_children", { id });
  ancestors = (id: number) => invoke<DirView[]>("disk_ancestors", { id });
  largestFiles = () => invoke<FileEntry[]>("disk_largest_files");
  reveal = (path: string) => invoke<void>("reveal_path", { path });
  cleanupTargets = () => invoke<CleanupTarget[]>("cleanup_targets");
  cleanupEstimate = (id: string) => invoke<CleanupEstimate>("cleanup_estimate", { id });
  cleanupRun(ids: string[], onProgress: (r: CleanupResult) => void) {
    const channel = new Channel<CleanupResult>();
    channel.onmessage = onProgress;
    return invoke<CleanupResult[]>("cleanup_run", { ids, onProgress: channel });
  }
}

// ---------- Preview (browser) ----------

const GB = 1024 ** 3;
const MB = 1024 ** 2;
type MockDir = [name: string, ownSize: number, children?: MockDir[]];

const MOCK: MockDir = ["C:\\", 9.1 * GB, [
  ["Users", 0, [
    ["alex", 0.4 * GB, [
      ["AppData", 0, [
        ["Local", 0, [
          ["Temp", 3.4 * GB, [["Temporary ASP.NET Files", 0.9 * GB]]],
          ["Microsoft", 0.3 * GB, [["Teams", 1.6 * GB], ["Edge", 1.1 * GB], ["Outlook", 4.2 * GB]]],
          ["Google", 0, [["Chrome", 2.8 * GB]]],
          ["Docker", 0, [["wsl", 21.5 * GB]]],
          ["npm-cache", 3.1 * GB],
        ]],
        ["Roaming", 1.2 * GB, [["Code", 0.8 * GB]]],
      ]],
      ["source", 0, [["repos", 0, [["ClientPortal", 6.2 * GB], ["Billing.Api", 2.4 * GB], ["vigil", 1.9 * GB]]]]],
      [".nuget", 0, [["packages", 5.7 * GB]]],
      ["Downloads", 7.8 * GB],
      ["OneDrive - Contoso", 3.3 * GB],
      ["Documents", 2.1 * GB],
    ]],
    ["Public", 0.1 * GB],
  ]],
  ["Windows", 4.5 * GB, [
    ["WinSxS", 9.8 * GB],
    ["System32", 6.1 * GB],
    ["Installer", 4.4 * GB],
    ["SoftwareDistribution", 2.7 * GB],
    ["Temp", 0.6 * GB],
    ["Microsoft.NET", 0.9 * GB],
  ]],
  ["Program Files", 0, [
    ["Microsoft Visual Studio", 14.2 * GB],
    ["Docker", 3.2 * GB],
    ["Microsoft Office", 3.9 * GB],
    ["dotnet", 2.6 * GB],
  ]],
  ["Program Files (x86)", 0, [["Microsoft SQL Server", 2.2 * GB], ["Common Files", 1.1 * GB]]],
  ["ProgramData", 0, [["Package Cache", 6.4 * GB], ["Microsoft", 1.9 * GB]]],
  ["$Recycle.Bin", 1.7 * GB],
]];

interface MockNode { view: DirView; children: number[]; parent: number | null }

function buildMock(): MockNode[] {
  const nodes: MockNode[] = [];
  const add = ([name, own, kids = []]: MockDir, parent: number | null, parentPath: string): MockNode => {
    const id = nodes.length;
    const path = parent === null ? name : `${parentPath}${parentPath.endsWith("\\") ? "" : "\\"}${name}`;
    const node: MockNode = {
      view: { id, name, path, size: 0, files: 0, dirs: 0, ownSize: own, ownFiles: Math.round(own / (450 * 1024)) + 3, hasChildren: kids.length > 0, incomplete: name === "Windows" },
      children: [],
      parent,
    };
    nodes.push(node);
    const built = kids.map((k) => add(k, id, path));
    built.sort((a, b) => b.view.size - a.view.size);
    node.children = built.map((b) => b.view.id);
    node.view.size = own + built.reduce((s, b) => s + b.view.size, 0);
    node.view.files = node.view.ownFiles + built.reduce((s, b) => s + b.view.files, 0);
    node.view.dirs = built.length + built.reduce((s, b) => s + b.view.dirs, 0) + Math.round(own / (40 * MB));
    return node;
  };
  add(MOCK, null, "");
  return nodes;
}

class PreviewStorage implements StorageService {
  private nodes = buildMock();
  private progressCbs = new Set<(p: ScanProgress) => void>();
  private doneCbs = new Set<(s: ScanSummary) => void>();
  private timer = 0;

  async volumes(): Promise<VolumeInfo[]> {
    return [
      { name: "Windows", mountPoint: "C:\\", fileSystem: "NTFS", kind: "SSD", removable: false, total: 238 * GB, available: 21.4 * GB,
        verdict: "Getting full — 21.4 GB free. Keep at least 10–15% free so Windows can update and stay fast." },
      { name: "Data", mountPoint: "D:\\", fileSystem: "NTFS", kind: "SSD", removable: false, total: 476 * GB, available: 301 * GB,
        verdict: "Plenty of room — 301.0 GB free." },
    ];
  }
  async pickFolder() {
    return window.prompt("Folder to analyze (preview)", "C:\\Users\\alex");
  }
  async startScan() {
    const total = this.nodes[0].view;
    let step = 0;
    window.clearInterval(this.timer);
    this.timer = window.setInterval(() => {
      step++;
      const f = Math.min(1, step / 14);
      this.progressCbs.forEach((cb) =>
        cb({ files: Math.round(total.files * f), dirs: Math.round(total.dirs * f), bytes: total.size * f, inaccessible: Math.round(12 * f),
          current: this.nodes[Math.min(this.nodes.length - 1, step * 3)].view.path }),
      );
      if (f >= 1) {
        window.clearInterval(this.timer);
        this.doneCbs.forEach((cb) => cb({ root: total, inaccessible: 12, durationMs: 41_300, cancelled: false }));
      }
    }, 250);
  }
  async cancelScan() {
    window.clearInterval(this.timer);
    this.doneCbs.forEach((cb) => cb({ root: this.nodes[0].view, inaccessible: 0, durationMs: 1000, cancelled: true }));
  }
  onProgress(cb: (p: ScanProgress) => void) {
    this.progressCbs.add(cb);
    return () => void this.progressCbs.delete(cb);
  }
  onDone(cb: (s: ScanSummary) => void) {
    this.doneCbs.add(cb);
    return () => void this.doneCbs.delete(cb);
  }
  async children(id: number) {
    return this.nodes[id].children.map((c) => this.nodes[c].view);
  }
  async ancestors(id: number) {
    const chain: DirView[] = [];
    for (let n: number | null = id; n !== null; n = this.nodes[n].parent) chain.unshift(this.nodes[n].view);
    return chain;
  }
  async largestFiles(): Promise<FileEntry[]> {
    return [
      { size: 21.5 * GB, path: "C:\\Users\\alex\\AppData\\Local\\Docker\\wsl\\disk\\docker_data.vhdx" },
      { size: 6.4 * GB, path: "C:\\hiberfil.sys" },
      { size: 2.7 * GB, path: "C:\\Users\\alex\\AppData\\Local\\Microsoft\\Outlook\\alex@contoso.com.ost" },
      { size: 2.1 * GB, path: "C:\\Users\\alex\\Downloads\\SQLServer2022-x64-ENU-Dev.iso" },
      { size: 1.4 * GB, path: "C:\\Users\\alex\\Downloads\\VisualStudioSetup-backup.zip" },
      { size: 0.9 * GB, path: "C:\\Users\\alex\\source\\repos\\ClientPortal\\db\\backup.bak" },
    ];
  }
  async reveal(path: string) {
    window.alert(`Would show in Explorer:\n${path}`);
  }
  async cleanupTargets(): Promise<CleanupTarget[]> {
    return [
      { id: "user-temp", name: "Your temporary files", minAgeHours: 24,
        description: "Leftovers from installers, updates and apps, in your personal Temp folder. Apps are supposed to delete them but often forget.",
        note: "Files modified in the last 24 hours are kept, in case an app is still using them.",
        paths: ["C:\\Users\\alex\\AppData\\Local\\Temp"] },
      { id: "windows-temp", name: "Windows temporary files", minAgeHours: 24,
        description: "Temporary files created by Windows itself and by services.",
        note: "Most of these need administrator rights; run Vigil as administrator to include them.",
        paths: ["C:\\Windows\\Temp"] },
      { id: "aspnet-temp", name: "Temporary ASP.NET Files", minAgeHours: 0,
        description: "Compiled copies of ASP.NET web sites. They are rebuilt automatically the next time a site starts, which takes a few extra seconds.",
        note: "Files used by a running site (IIS, IIS Express, Visual Studio debugging) are locked and skipped. Stop them first to free more.",
        paths: ["C:\\Users\\alex\\AppData\\Local\\Temp\\Temporary ASP.NET Files", "C:\\Windows\\Microsoft.NET\\Framework64\\v4.0.30319\\Temporary ASP.NET Files"] },
    ];
  }
  async cleanupEstimate(id: string): Promise<CleanupEstimate> {
    await new Promise((r) => setTimeout(r, 500 + Math.random() * 600));
    const data: Record<string, [number, number, number, number]> = {
      "user-temp": [11_482, 2.9 * GB, 214, 480 * MB],
      "windows-temp": [1_904, 610 * MB, 12, 3 * MB],
      "aspnet-temp": [6_311, 1.2 * GB, 0, 0],
    };
    const [files, bytes, recentFiles, recentBytes] = data[id] ?? [0, 0, 0, 0];
    return { id, files, bytes, recentFiles, recentBytes };
  }
  async cleanupRun(ids: string[], onProgress: (r: CleanupResult) => void) {
    const results: CleanupResult[] = [];
    for (const id of ids) {
      const est = await this.cleanupEstimate(id);
      for (let i = 1; i <= 5; i++) {
        await new Promise((r) => setTimeout(r, 180));
        onProgress({ id, deletedFiles: Math.round((est.files * i * 0.9) / 5), freedBytes: (est.bytes * i * 0.88) / 5, removedDirs: i * 7, inUse: i * 3, denied: id === "windows-temp" ? i * 40 : 0, failed: 0 });
      }
      results.push({ id, deletedFiles: Math.round(est.files * 0.9), freedBytes: est.bytes * 0.88, removedDirs: 35, inUse: 15, denied: id === "windows-temp" ? 200 : 0, failed: 0 });
    }
    return results;
  }
}

export const storage: StorageService = isDesktop ? new TauriStorage() : new PreviewStorage();
