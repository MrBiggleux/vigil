// Hardware & software inventory (src-tauri → vigil-core/src/inventory).

import { invoke } from "@tauri-apps/api/core";
import { isDesktop } from "./backend";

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

export async function loadInventory(refresh = false): Promise<Inventory> {
  if (cache && !refresh) return cache;
  cache = isDesktop ? await invoke<Inventory>("system_inventory", { refresh }) : await previewInventory();
  return cache;
}

/** Last loaded inventory, for the AI context (no fetch). */
export const cachedInventory = () => cache;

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
  return {
    collectedMs: 1840,
    sections: [
      {
        id: "summary",
        title: "Summary",
        groups: [
          {
            id: "overview", title: "This computer", tone: "neutral",
            summary: "Firmware dated 2022-03-14: the computer is probably 4 years old, mid-life for a work laptop.",
            fields: [
              f("Model", "Contoso ProBook 640 G9"), f("Processor", "12th Gen Intel(R) Core(TM) i7-1265U"),
              f("Memory", "16.0 GB"), f("Graphics", "Intel(R) Iris(R) Xe Graphics"),
              f("Main disk", "SAMSUNG MZVL2512HCJQ (476.9 GB, NVMe)"), f("Windows", "Microsoft Windows 11 Enterprise"),
            ],
            table: null,
          },
        ],
      },
      {
        id: "hardware",
        title: "Hardware",
        groups: [
          { id: "computer", title: "Computer", tone: "neutral", summary: null, table: null, fields: [
            f("Manufacturer", "Contoso"), f("Model", "ProBook 640 G9"), f("System type", "x64-based PC"),
            f("Motherboard", "Contoso 8A6B"), f("BIOS / UEFI", "Contoso U78 Ver. 01.14.00"), f("Firmware date", "2022-03-14"),
            f("Domain", "corp.contoso.com", true), f("Serial number", "5CG2131XYZ", true)] },
          { id: "cpu", title: "Processor", tone: "neutral",
            summary: "10 cores that can each run two tasks at once (12 threads), so it can juggle many apps in parallel.", table: null,
            fields: [f("Model", "12th Gen Intel(R) Core(TM) i7-1265U"), f("Cores", "10"), f("Threads", "12"), f("Base speed", "1.80 GHz"),
              f("L2 cache", "6.5 MB"), f("L3 cache", "12 MB"), f("Virtualization", "Enabled (WSL, Docker and Hyper-V can run)")] },
          { id: "memory", title: "Memory", tone: "good",
            summary: "16 GB is comfortable for most professional work. All slots are used: upgrading means replacing modules with bigger ones.",
            fields: [f("Installed", "16.0 GB"), f("Type", "DDR4"), f("Slots", "2 used of 2"), f("Maximum supported", "64.0 GB")],
            table: { columns: ["Slot", "Size", "Type", "Speed", "Manufacturer", "Part number"], rows: [
              ["DIMM 1", "8.0 GB", "DDR4", "3200 MT/s", "Samsung", "M471A1K43EB1-CWE"],
              ["DIMM 2", "8.0 GB", "DDR4", "3200 MT/s", "Samsung", "M471A1K43EB1-CWE"]] } },
          { id: "graphics", title: "Graphics", tone: "warning",
            summary: "A graphics driver is about 2 years old. Updating it (through your manufacturer or IT) often fixes display glitches and sluggish video calls.",
            fields: [], table: { columns: ["Adapter", "Memory", "Driver", "Driver date", "Display mode"], rows: [
              ["Intel(R) Iris(R) Xe Graphics", "1.0 GB", "31.0.101.4091", "2023-01-20", "1920 × 1080 @ 60 Hz"]] } },
          { id: "disks", title: "Storage devices", tone: "good",
            summary: "NVMe SSD: the fastest kind of storage in common use. The disk is unlikely to be a bottleneck.", fields: [],
            table: { columns: ["Disk", "Size", "Type", "Connection", "Health"], rows: [["SAMSUNG MZVL2512HCJQ", "476.9 GB", "SSD", "NVMe", "Healthy"]] } },
          { id: "battery", title: "Battery", tone: "warning",
            summary: "The battery holds 74% of its original capacity: noticeably worn, but usable.",
            fields: [f("Charge", "86%"), f("Power", "Plugged in"), f("Design capacity", "51000 mWh"), f("Full charge capacity", "37740 mWh"), f("Health", "74%")], table: null },
          { id: "adapters", title: "Network adapters", tone: "neutral", summary: null, fields: [],
            table: { columns: ["Connection", "Adapter", "Status", "Link speed"], rows: [
              ["Wi-Fi", "Intel(R) Wi-Fi 6E AX211 160MHz", "Connected", "1 Gbit/s"], ["Ethernet", "Intel(R) Ethernet Connection I219-LM", "Not connected", ""]] } },
        ],
      },
      {
        id: "software",
        title: "Software",
        groups: [
          { id: "os", title: "Windows", tone: "warning",
            summary: "Not restarted for 12 days. A restart clears leaks and finishes pending updates; \"Shut down\" with Fast Startup does not count as a restart.",
            fields: [f("Edition", "Microsoft Windows 11 Enterprise"), f("Version", "24H2"), f("Build", "26100.2314"), f("Architecture", "64-bit"),
              f("Installed on", "2024-10-02"), f("Running for", "12 days 3 h"), f("Computer name", "WORK-LAPTOP", true)], table: null },
          { id: "startup", title: "Startup programs", tone: "warning",
            summary: "16 programs start with Windows — a lot. They slow down start-up and use memory all day. Disable unneeded ones in Task Manager → Startup apps.",
            fields: [], table: { columns: ["Program", "State", "For", "Command"], rows: [
              ["Microsoft Teams", "Enabled", "You", "\"ms-teams.exe\" msteams:system-initiated"],
              ["OneDrive", "Enabled", "You", "\"C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe\" /background"],
              ["Docker Desktop", "Enabled", "You", "C:\\Program Files\\Docker\\Docker\\Docker Desktop.exe -Autostart"],
              ["Spotify", "Enabled", "You", "\"C:\\Users\\alex\\AppData\\Roaming\\Spotify\\Spotify.exe\" --autostart"],
              ["SecurityHealth", "Enabled", "All users", "%windir%\\system32\\SecurityHealthSystray.exe"],
              ["Zoom", "Disabled", "You", "\"C:\\Users\\alex\\AppData\\Roaming\\Zoom\\bin\\Zoom.exe\" --autostart"]] } },
          { id: "programs", title: "Installed programs", tone: "neutral",
            summary: "142 programs installed. Programs you never use still take disk space, and some run updaters or services in the background.",
            fields: [], table: { columns: ["Program", "Version", "Publisher", "Installed", "Size"], rows: [
              ["7-Zip 24.08 (x64)", "24.08", "Igor Pavlov", "2024-10-03", "5 MB"],
              ["Docker Desktop", "4.36.0", "Docker Inc.", "2024-11-02", ""],
              ["Git", "2.47.0", "The Git Development Community", "2024-10-10", "339 MB"],
              ["Microsoft SQL Server Management Studio - 20.2", "20.2.30.0", "Microsoft Corporation", "2024-09-12", "1.4 GB"],
              ["Microsoft Visual Studio Code", "1.95.3", "Microsoft Corporation", "2024-11-14", "402 MB"],
              ["Node.js", "22.11.0", "Node.js Foundation", "2024-11-01", "96 MB"],
              ["Visual Studio Professional 2022", "17.12.0", "Microsoft Corporation", "2024-11-13", ""]] } },
          { id: "dotnet", title: ".NET", tone: "neutral",
            summary: "6 .NET SDKs are installed side by side. Old ones can be removed from Installed apps to save several hundred MB each.",
            fields: [], table: { columns: ["Component", "Versions"], rows: [
              [".NET Framework", "4.8.1"], ["Microsoft.AspNetCore.App", "6.0.33, 8.0.10, 9.0.0"], ["Microsoft.NETCore.App", "6.0.33, 8.0.10, 9.0.0"],
              ["SDKs", "6.0.425, 7.0.410, 8.0.110, 8.0.403, 9.0.100-rc.2, 9.0.100"]] } },
          { id: "security", title: "Security", tone: "good", summary: "Defender is protecting this computer in real time.", table: null,
            fields: [f("Microsoft Defender", "Active"), f("Real-time protection", "On"), f("Definitions updated", "2026-11-09"), f("Secure Boot", "On")] },
        ],
      },
    ],
  };
}
