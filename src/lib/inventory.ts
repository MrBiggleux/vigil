// Hardware & software inventory (src-tauri → vigil-core/src/inventory).

import { invoke } from "@tauri-apps/api/core";
import { getLocale, getT } from "../i18n";
import { isDesktop } from "./backend";
import { bytes, num, pct } from "./format";

export type Tone = "good" | "neutral" | "warning" | "bad";

export interface Field {
  label: string;
  value: string;
  private: boolean;
}

export interface Table {
  columns: string[];
  rows: string[][];
}

export interface Group {
  id: string;
  title: string;
  summary: string | null;
  tone: Tone;
  fields: Field[];
  table: Table | null;
}

export interface Section {
  id: string;
  title: string;
  groups: Group[];
}

export interface Inventory {
  sections: Section[];
  collectedMs: number;
}

let cache: Inventory | null = null;
let cacheLocale = "";

export async function loadInventory(refresh = false): Promise<Inventory> {
  // Texts come in the current language: reload after a language change.
  if (cache && !refresh && cacheLocale === getLocale()) return cache;
  cacheLocale = getLocale();
  cache = isDesktop ? await invoke<Inventory>("system_inventory", { refresh }) : await previewInventory();
  return cache;
}

/** Last loaded inventory, for the AI context (no fetch). */
export const cachedInventory = () => cache;
/** An inventory from the native app (assistant window), for the AI context. */
export const primeInventory = (inv: Inventory | null) => {
  cache = inv;
  cacheLocale = getLocale();
};

/** Plain-text report for a support ticket. Private fields are optional. */
export function inventoryText(inv: Inventory, includePrivate: boolean): string {
  const out: string[] = [];
  for (const section of inv.sections) {
    out.push(`=== ${section.title.toUpperCase()} ===`);
    for (const g of section.groups) {
      out.push("", `## ${g.title}`);
      if (g.summary) out.push(g.summary);
      for (const f of g.fields) if (includePrivate || !f.private) out.push(`${f.label}: ${f.value}`);
      if (g.table) {
        out.push(g.table.columns.join(" | "));
        g.table.rows.forEach((r) => out.push(r.join(" | ")));
      }
    }
    out.push("");
  }
  return out.join("\n");
}

const f = (label: string, value: string, priv = false): Field => ({ label, value, private: priv });

async function previewInventory(): Promise<Inventory> {
  await new Promise((r) => setTimeout(r, 700));
  const t = getT();
  const { sections: sec, groups: g, summaries: sum, labels: l, values: v } = t.system.preview;
  const GB = 1024 ** 3;
  const MB = 1024 ** 2;
  const unit = (value: number, digits: number, u: string) => `${num(value, digits)}${getLocale() === "fr" ? "\u202f" : " "}${u}`;
  return {
    collectedMs: 1840,
    sections: [
      {
        id: "summary",
        title: sec.summary,
        groups: [
          {
            id: "overview", title: g.overview, tone: "neutral",
            summary: sum.overview,
            fields: [
              f(l.model, "Contoso ProBook 640 G9"), f(l.processor, "12th Gen Intel(R) Core(TM) i7-1265U"),
              f(l.memory, bytes(16 * GB)), f(l.graphics, "Intel(R) Iris(R) Xe Graphics"),
              f(l.mainDisk, `SAMSUNG MZVL2512HCJQ (${bytes(476.9 * GB)}, NVMe)`), f(l.windows, "Microsoft Windows 11 Enterprise"),
            ],
            table: null,
          },
        ],
      },
      {
        id: "hardware",
        title: sec.hardware,
        groups: [
          { id: "computer", title: g.computer, tone: "neutral", summary: null, table: null, fields: [
            f(l.manufacturer, "Contoso"), f(l.model, "ProBook 640 G9"), f(l.systemType, "x64-based PC"),
            f(l.motherboard, "Contoso 8A6B"), f(l.bios, "Contoso U78 Ver. 01.14.00"), f(l.firmwareDate, "2022-03-14"),
            f(l.domain, "corp.contoso.com", true), f(l.serial, "5CG2131XYZ", true)] },
          { id: "cpu", title: g.cpu, tone: "neutral", summary: sum.cpu, table: null,
            fields: [f(l.model, "12th Gen Intel(R) Core(TM) i7-1265U"), f(l.cores, "10"), f(l.threads, "12"), f(l.baseSpeed, unit(1.8, 2, "GHz")),
              f(l.l2, unit(6.5, 1, t.common.units.mb)), f(l.l3, unit(12, 0, t.common.units.mb)), f(l.virtualization, v.virtualizationOn)] },
          { id: "memory", title: g.memory, tone: "good", summary: sum.memory,
            fields: [f(l.installed, bytes(16 * GB)), f(l.type, "DDR4"), f(l.slots, v.slotsUsed(2, 2)), f(l.maxSupported, bytes(64 * GB))],
            table: { columns: [l.slot, l.size, l.type, l.speed, l.manufacturer, l.partNumber], rows: [
              ["DIMM 1", bytes(8 * GB), "DDR4", "3200 MT/s", "Samsung", "M471A1K43EB1-CWE"],
              ["DIMM 2", bytes(8 * GB), "DDR4", "3200 MT/s", "Samsung", "M471A1K43EB1-CWE"]] } },
          { id: "graphics", title: g.graphics, tone: "warning", summary: sum.graphics,
            fields: [], table: { columns: [l.adapter, l.memory, l.driver, l.driverDate, l.displayMode], rows: [
              ["Intel(R) Iris(R) Xe Graphics", bytes(1 * GB), "31.0.101.4091", "2023-01-20", "1920 × 1080 @ 60 Hz"]] } },
          { id: "disks", title: g.disks, tone: "good", summary: sum.disks, fields: [],
            table: { columns: [l.disk, l.size, l.type, l.connection, l.health], rows: [["SAMSUNG MZVL2512HCJQ", bytes(476.9 * GB), "SSD", "NVMe", v.healthy]] } },
          { id: "battery", title: g.battery, tone: "warning", summary: sum.battery,
            fields: [f(l.charge, pct(86)), f(l.power, v.pluggedIn), f(l.designCapacity, "51000 mWh"), f(l.fullCapacity, "37740 mWh"), f(l.health, pct(74))], table: null },
          { id: "adapters", title: g.adapters, tone: "neutral", summary: null, fields: [],
            table: { columns: [l.connection, l.adapter, l.status, l.linkSpeed], rows: [
              ["Wi-Fi", "Intel(R) Wi-Fi 6E AX211 160MHz", v.connected, "1 Gbit/s"], ["Ethernet", "Intel(R) Ethernet Connection I219-LM", v.notConnected, ""]] } },
        ],
      },
      {
        id: "software",
        title: sec.software,
        groups: [
          { id: "os", title: g.os, tone: "warning", summary: sum.os,
            fields: [f(l.edition, "Microsoft Windows 11 Enterprise"), f(l.version, "24H2"), f(l.build, "26100.2314"), f(l.architecture, "64-bit"),
              f(l.installedOn, "2024-10-02"), f(l.runningFor, v.runningFor(12, 3)), f(l.computerName, "WORK-LAPTOP", true)], table: null },
          { id: "startup", title: g.startup, tone: "warning", summary: sum.startup,
            fields: [], table: { columns: [l.program, l.state, l.for, l.command], rows: [
              ["Microsoft Teams", v.enabled, v.you, "\"ms-teams.exe\" msteams:system-initiated"],
              ["OneDrive", v.enabled, v.you, "\"C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe\" /background"],
              ["Docker Desktop", v.enabled, v.you, "C:\\Program Files\\Docker\\Docker\\Docker Desktop.exe -Autostart"],
              ["Spotify", v.enabled, v.you, "\"C:\\Users\\alex\\AppData\\Roaming\\Spotify\\Spotify.exe\" --autostart"],
              ["SecurityHealth", v.enabled, v.allUsers, "%windir%\\system32\\SecurityHealthSystray.exe"],
              ["Zoom", v.disabled, v.you, "\"C:\\Users\\alex\\AppData\\Roaming\\Zoom\\bin\\Zoom.exe\" --autostart"]] } },
          { id: "programs", title: g.programs, tone: "neutral", summary: sum.programs,
            fields: [], table: { columns: [l.program, l.version, l.publisher, l.installed, l.size], rows: [
              ["7-Zip 24.08 (x64)", "24.08", "Igor Pavlov", "2024-10-03", bytes(5 * MB)],
              ["Docker Desktop", "4.36.0", "Docker Inc.", "2024-11-02", ""],
              ["Git", "2.47.0", "The Git Development Community", "2024-10-10", bytes(339 * MB)],
              ["Microsoft SQL Server Management Studio - 20.2", "20.2.30.0", "Microsoft Corporation", "2024-09-12", bytes(1.4 * GB)],
              ["Microsoft Visual Studio Code", "1.95.3", "Microsoft Corporation", "2024-11-14", bytes(402 * MB)],
              ["Node.js", "22.11.0", "Node.js Foundation", "2024-11-01", bytes(96 * MB)],
              ["Visual Studio Professional 2022", "17.12.0", "Microsoft Corporation", "2024-11-13", ""]] } },
          { id: "dotnet", title: g.dotnet, tone: "neutral", summary: sum.dotnet,
            fields: [], table: { columns: [l.component, l.versions], rows: [
              [".NET Framework", "4.8.1"], ["Microsoft.AspNetCore.App", "6.0.33, 8.0.10, 9.0.0"], ["Microsoft.NETCore.App", "6.0.33, 8.0.10, 9.0.0"],
              ["SDKs", "6.0.425, 7.0.410, 8.0.110, 8.0.403, 9.0.100-rc.2, 9.0.100"]] } },
          { id: "security", title: g.security, tone: "good", summary: sum.security, table: null,
            fields: [f(l.defender, v.active), f(l.realTime, v.on), f(l.definitions, "2026-11-09"), f(l.secureBoot, v.on)] },
        ],
      },
    ],
  };
}
