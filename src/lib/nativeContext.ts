// The assistant window of the native version: the pages' data arrives from the
// native app (vigil-assistant/src/protocol.rs, `context` messages) and fills the
// same stores the web pages fill, so `buildContext` writes the same prompt in
// both versions.

import { activity, type ActivityEvent } from "./activity";
import { setCrashDossier } from "./crashes";
import { setThermalLines } from "./thermal";
import { primeHealth, type HealthReport } from "./health";
import { primeTimeline, type Timeline } from "./history";
import { primeInventory, type Inventory } from "./inventory";
import { primeOptimizer, type OptimizerView } from "./optimizer";
import { scanStore, type ScanState } from "./scanStore";
import { setServicesSnapshot } from "./servicesStore";
import { setSoftwareSnapshot } from "./softwareStore";
import type { ServiceRow } from "./services";
import type { Policy, SoftwareApp } from "./software";
import { setShownReport, type WeeklyReport } from "./weekly";

export type ContextSection = "services" | "software" | "storage" | "system" | "timeline" | "weekly" | "activity" | "optimizer" | "crashes" | "thermal";

/** Applies one section; unknown sections (a newer native app) are ignored. */
export function applyNativeContext(section: string, data: unknown) {
  switch (section as ContextSection) {
    case "services":
      setServicesSnapshot((data as ServiceRow[] | null) ?? []);
      break;
    case "software": {
      const d = data as { apps: SoftwareApp[]; policies: Record<string, Policy> } | null;
      setSoftwareSnapshot(d?.apps ?? [], d?.policies ?? {});
      break;
    }
    case "storage":
      if (data) scanStore.prime(data as Pick<ScanState, "summary" | "topFolders" | "largestFiles">);
      break;
    case "system": {
      const d = data as { inventory: Inventory | null; health: HealthReport | null } | null;
      primeInventory(d?.inventory ?? null);
      primeHealth(d?.health ?? null);
      break;
    }
    case "timeline":
      primeTimeline((data as Timeline | null) ?? null);
      break;
    case "weekly":
      setShownReport((data as WeeklyReport | null) ?? null);
      break;
    case "activity":
      activity.prime((data as ActivityEvent[] | null) ?? []);
      break;
    case "optimizer":
      if (data) primeOptimizer(data as OptimizerView);
      break;
    case "thermal":
      setThermalLines((data as { lines?: string[] } | null)?.lines);
      break;
    case "crashes":
      setCrashDossier((data as { dossier?: string } | null)?.dossier ?? null);
      break;
  }
}

/** All the sections the native app sent before the page was ready. */
export function applyNativeContexts(all: Record<string, unknown> | null | undefined) {
  for (const [section, data] of Object.entries(all ?? {})) applyNativeContext(section, data);
}
