// Scan state that outlives the Storage view: you can start a scan, look at
// other screens, and come back to it.
//
// React tip: `useSyncExternalStore` is the idiomatic way to read a store that
// lives outside React (much like subscribing to an RxJS BehaviorSubject from
// an Angular component). Components re-render whenever the snapshot changes.

import { useSyncExternalStore } from "react";
import { storage, type DirView, type FileEntry, type ScanProgress, type ScanSummary } from "./storage";

export interface ScanState {
  phase: "idle" | "scanning" | "done";
  path: string | null;
  progress: ScanProgress | null;
  summary: ScanSummary | null;
  topFolders: DirView[];
  largestFiles: FileEntry[];
  error: string | null;
}

let state: ScanState = {
  phase: "idle",
  path: null,
  progress: null,
  summary: null,
  topFolders: [],
  largestFiles: [],
  error: null,
};
const listeners = new Set<() => void>();
let wired = false;

function set(patch: Partial<ScanState>) {
  state = { ...state, ...patch }; // new object => React sees a change
  listeners.forEach((l) => l());
}

function wire() {
  if (wired) return;
  wired = true;
  storage.onProgress((progress) => state.phase === "scanning" && set({ progress }));
  storage.onDone(async (summary) => {
    const [topFolders, largestFiles] = await Promise.all([storage.children(summary.root.id), storage.largestFiles()]);
    set({ phase: "done", summary, topFolders, largestFiles });
  });
}

export const scanStore = {
  get: () => state,
  subscribe(listener: () => void) {
    wire();
    listeners.add(listener);
    return () => void listeners.delete(listener);
  },
  async start(path: string) {
    wire();
    set({ phase: "scanning", path, progress: null, summary: null, topFolders: [], largestFiles: [], error: null });
    try {
      await storage.startScan(path);
    } catch (e) {
      set({ phase: "idle", error: String(e) });
    }
  },
  cancel: () => storage.cancelScan(),
  /** A finished scan from elsewhere (the native app, for the assistant's context). */
  prime(s: Pick<ScanState, "summary" | "topFolders" | "largestFiles">) {
    set({ phase: "done", path: s.summary?.root.path ?? null, progress: null, error: null, ...s });
  },
};

export function useScan(): ScanState {
  return useSyncExternalStore(scanStore.subscribe, scanStore.get);
}
