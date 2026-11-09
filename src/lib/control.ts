// Ending processes (src-tauri → vigil-core/src/control.rs).

import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "./backend";
import { getT } from "../i18n";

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
  const t = getT().apps.endResult;
  const parts: string[] = [];
  if (r.ended.length) parts.push(t.ended(r.ended.length));
  if (r.failed.length) parts.push(t.failed(r.failed.length));
  if (r.refused.length) parts.push(t.refused(r.refused.length));
  return parts.join(" ") || t.nothing;
}
