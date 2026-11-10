// Columns of the process table (Apps › an app's detail): widths the user can
// drag, and the sort chosen by clicking a header. Both are remembered.

import { useCallback, useState } from "react";
import type { ProcessInfo } from "./types";

export type ProcColumn = "name" | "pid" | "cpu" | "memory" | "network" | "commandLine";

/** Default widths in px. The command line also takes whatever room is left. */
export const DEFAULT_WIDTHS: Record<ProcColumn, number> = {
  name: 190,
  pid: 64,
  cpu: 64,
  memory: 84,
  network: 84,
  commandLine: 200,
};

export const MIN_WIDTH = 48;
const MAX_WIDTH = 900;
const WIDTHS_KEY = "vigil.proc.widths";
const SORT_KEY = "vigil.proc.sort";

/** `null` = the tree order (parents before their children). */
export type ProcSort = { column: ProcColumn; desc: boolean } | null;

function read<T>(key: string): T | null {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

function write(key: string, value: unknown) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* storage unavailable: not remembered */
  }
}

/**
 * Column widths, remembered between sessions.
 *
 * React tip: the initializer function passed to useState runs only on the first
 * render, so localStorage is read once, not at every report.
 */
export function useColumnWidths() {
  const [widths, setWidths] = useState<Record<ProcColumn, number>>(() => ({
    ...DEFAULT_WIDTHS,
    ...(read<Partial<Record<ProcColumn, number>>>(WIDTHS_KEY) ?? {}),
  }));

  const resize = useCallback((column: ProcColumn, width: number, save: boolean) => {
    setWidths((w) => {
      const next = { ...w, [column]: Math.round(Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, width))) };
      if (save) write(WIDTHS_KEY, next);
      return next;
    });
  }, []);

  const reset = useCallback((column: ProcColumn) => {
    setWidths((w) => {
      const next = { ...w, [column]: DEFAULT_WIDTHS[column] };
      write(WIDTHS_KEY, next);
      return next;
    });
  }, []);

  return { widths, resize, reset };
}

/** Narrowest the rows may get: every column at its width, the gaps, the buttons and the padding. */
export function minRowWidth(w: Record<ProcColumn, number>): number {
  return Object.values(w).reduce((a, b) => a + b, 0) + 120 + 6 * 12 + 24;
}

/** The grid template for the rows: fixed widths, the command line stretches, then the buttons. */
export function gridTemplate(w: Record<ProcColumn, number>): string {
  return `${w.name}px ${w.pid}px ${w.cpu}px ${w.memory}px ${w.network}px minmax(${w.commandLine}px, 1fr) 120px`;
}

/**
 * The sort, remembered. Clicking a header sorts by it (numbers biggest first,
 * text A→Z), clicking again reverses, a third click goes back to the tree order.
 */
export function useProcSort() {
  const [sort, setSort] = useState<ProcSort>(() => read<ProcSort>(SORT_KEY));
  const toggle = useCallback((column: ProcColumn) => {
    setSort((s) => {
      const textual = column === "name" || column === "commandLine";
      const first = { column, desc: !textual };
      let next: ProcSort;
      if (!s || s.column !== column) next = first;
      else if (s.desc === first.desc) next = { column, desc: !s.desc };
      else next = null;
      write(SORT_KEY, next);
      return next;
    });
  }, []);
  const clear = useCallback(() => {
    write(SORT_KEY, null);
    setSort(null);
  }, []);
  return { sort, toggle, clear };
}

type Row = ProcessInfo & { commandLine?: string };

/** Sorts a copy of the rows; the tree order is kept when `sort` is null. */
export function sortRows<T extends Row>(rows: T[], sort: ProcSort, perAppNet: boolean): T[] {
  if (!sort) return rows;
  const value = (p: T): number | string => {
    switch (sort.column) {
      case "name":
        return p.name.toLowerCase();
      case "pid":
        return p.pid;
      case "cpu":
        return p.cpu;
      case "memory":
        return p.memory;
      case "network":
        return perAppNet ? p.net.received + p.net.sent : p.net.connections;
      case "commandLine":
        return (p.commandLine ?? "").toLowerCase();
    }
  };
  const dir = sort.desc ? -1 : 1;
  return [...rows].sort((a, b) => {
    const x = value(a);
    const y = value(b);
    const c = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y));
    // Ties keep a stable, predictable order.
    return c !== 0 ? c * dir : a.pid - b.pid;
  });
}
