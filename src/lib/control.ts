// Ending processes (src-tauri → vigil-core/src/control.rs).

import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "./backend";

export interface EndReport {
  ended: string[];
  failed: string[];
  refused: string[];
}

export async function endProcesses(pids: number[], tree: boolean): Promise<EndReport> {
  if (isDesktop) return invoke<EndReport>("end_processes", { pids, tree });
  await new Promise((r) => setTimeout(r, 400));
  return { ended: pids.map((p) => `preview.exe (${p})`), failed: [], refused: [] };
}

export function describeReport(r: EndReport): string {
  const parts: string[] = [];
  if (r.ended.length) parts.push(`Ended ${r.ended.length} process${r.ended.length > 1 ? "es" : ""}.`);
  if (r.failed.length)
    parts.push(`${r.failed.length} could not be ended (they may run as administrator — start Vigil as administrator to end them).`);
  if (r.refused.length) parts.push(`${r.refused.length} protected Windows process(es) were left alone.`);
  return parts.join(" ") || "Nothing to end.";
}
