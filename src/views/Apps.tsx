import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useMemo, useRef, useState } from "react";
import { LineChart, type Series } from "../components/LineChart";
import type { HistoryPoint } from "../hooks/useReport";
import { ChevronIcon, SearchIcon, SparkleIcon } from "../components/Icons";
import type { RequestAi } from "../App";
import { describeReport, endProcesses } from "../lib/control";
import { InfoTip } from "../components/InfoTip";
import { bytes, pct, rate, ratio } from "../lib/format";
import type { AppGroup, Report } from "../lib/types";

type SortKey = "memory" | "cpu" | "virtualMemory" | "disk";

const SORTS: { key: SortKey; label: string }[] = [
  { key: "memory", label: "Memory" },
  { key: "cpu", label: "Processor" },
  { key: "virtualMemory", label: "Virtual memory" },
  { key: "disk", label: "Disk" },
];

const metric = (a: AppGroup, key: SortKey) => (key === "disk" ? a.diskRead + a.diskWrite : a[key]);

/** Position of each measure in a history sample (`AppSample`). */
const SAMPLE_INDEX: Record<SortKey, number> = { cpu: 0, memory: 1, virtualMemory: 2, disk: 3 };
const FORMAT: Record<SortKey, (v: number) => string> = {
  cpu: (v) => pct(v, v < 10 ? 1 : 0),
  memory: (v) => bytes(v),
  virtualMemory: (v) => bytes(v),
  disk: (v) => rate(v),
};
const CHART_TITLE: Record<SortKey, string> = {
  cpu: "Processor use",
  memory: "Memory use",
  virtualMemory: "Virtual memory",
  disk: "Disk activity",
};
const SLOTS = 4;

/** The whole PC for a measure (virtual memory: all apps, there is no PC-wide figure in bytes). */
function wholePc(h: HistoryPoint, sort: SortKey): number {
  switch (sort) {
    case "cpu":
      return h.cpu;
    case "memory":
      return h.memoryUsed;
    case "disk":
      return h.disk;
    case "virtualMemory":
      return Object.values(h.apps).reduce((sum, a) => sum + a[2], 0);
  }
}

/**
 * Gives each charted app a colour slot that it keeps while it stays in the
 * chart: colour follows the app, never its rank.
 *
 * React tip: a ref holds data that must survive renders without causing one.
 */
function useStableSlots(keys: string[]): Map<string, number> {
  const slots = useRef(new Map<string, number>());
  const signature = keys.join("\n"); // same apps → same result, even from a new array
  return useMemo(() => {
    const prev = slots.current;
    const next = new Map<string, number>();
    const list = signature ? signature.split("\n") : [];
    for (const k of list) if (prev.has(k)) next.set(k, prev.get(k)!);
    const used = new Set(next.values());
    for (const k of list) {
      if (next.has(k)) continue;
      let slot = 1;
      while (used.has(slot)) slot++;
      next.set(k, slot);
      used.add(slot);
    }
    slots.current = next;
    return next;
  }, [signature]);
}

export function Apps({ report, history, onAskAi }: { report: Report; history: HistoryPoint[]; onAskAi: RequestAi }) {
  const [sort, setSort] = useState<SortKey>("memory");
  const [query, setQuery] = useState("");
  const [expanded, setExpanded] = useState<string | null>(null);
  // React tip: useDeferredValue keeps typing snappy while the list re-renders.
  const deferredQuery = useDeferredValue(query);

  // Paused sorting: rows keep the order they had, so they stop jumping around
  // while you read or click. Choosing a sort still re-sorts once.
  const [paused, setPaused] = useState(false);
  const [resorts, setResorts] = useState(0);
  const frozen = useRef<{ order: Map<string, number>; resorts: number }>({ order: new Map(), resorts: -1 });

  // React tip: useMemo is like a pure Angular pipe — recomputed only when inputs change.
  const apps = useMemo(() => {
    const q = deferredQuery.trim().toLowerCase();
    const sorted = report.apps
      .filter((a) => !q || a.displayName.toLowerCase().includes(q) || a.key.includes(q))
      .sort((a, b) => metric(b, sort) - metric(a, sort));
    const keep = frozen.current;
    if (!paused || keep.resorts !== resorts) {
      // Remember this order (a ref: it changes nothing on screen by itself).
      frozen.current = { order: new Map(sorted.map((a, i) => [a.key, i])), resorts };
      return sorted.slice(0, 60);
    }
    // Known apps in their remembered order; newcomers after them, by size.
    const rank = (a: AppGroup) => keep.order.get(a.key) ?? Number.MAX_SAFE_INTEGER;
    return [...sorted].sort((a, b) => rank(a) - rank(b)).slice(0, 60);
  }, [report.apps, sort, deferredQuery, paused, resorts]);

  const max = Math.max(1, ...apps.map((a) => metric(a, sort)));
  const charted = useMemo(() => apps.slice(0, SLOTS).filter((a) => metric(a, sort) > 0).map((a) => a.key), [apps, sort]);
  const slots = useStableSlots(charted);
  const total = report.memory.total;

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Apps</h1>
          <p className="muted">
            {report.apps.length} apps running as {report.apps.reduce((n, a) => n + a.processCount, 0)} processes.
            Click a row to see what it is and the processes behind it.
          </p>
        </div>
      </header>

      <div className="toolbar">
        <label className="search">
          <SearchIcon />
          <input placeholder="Find an app…" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <div className="segmented">
          {SORTS.map((s) => (
            <button
              key={s.key}
              className={sort === s.key ? "on" : ""}
              onClick={() => {
                setSort(s.key);
                setResorts((n) => n + 1);
              }}
            >
              {s.label}
            </button>
          ))}
        </div>
        <button
          className={`btn sort-pause ${paused ? "on" : ""}`}
          aria-pressed={paused}
          onClick={() => setPaused((p) => !p)}
          title={paused ? "Rows keep their place. Click to sort live again." : "Keep rows in place while you read (they still update)."}
        >
          {paused ? "▶ Resume sorting" : "❚❚ Pause sorting"}
        </button>
      </div>

      <AppsOverTime history={history} apps={apps} keys={charted} slots={slots} sort={sort} />

      <div className="table card">
        <div className="table-row table-header">
          <span>App</span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-cpu)", background: "var(--m-cpu)" } as React.CSSProperties} /> Processor <InfoTip text="Share of the whole processor this app uses right now." />
          </span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-memory)", background: "var(--m-memory)" } as React.CSSProperties} /> Memory <InfoTip text="RAM used by the app and the helper processes it started (private working set) — the same figure as Task Manager." />
          </span>
          <span className="num">
            <span className="metric-dot hollow" style={{ "--metric": "var(--m-memory)", background: "var(--m-memory)" } as React.CSSProperties} /> Virtual <InfoTip text="Memory the app has reserved. It counts against the commit limit even when not in RAM." />
          </span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-disk)", background: "var(--m-disk)" } as React.CSSProperties} /> Disk <InfoTip text="Data read from and written to the drive each second." />
          </span>
        </div>

        <AnimatePresence initial={false}>
          {apps.map((app) => {
            const open = expanded === app.key;
            return (
              <motion.div key={app.key} layout="position" transition={{ type: "spring", stiffness: 500, damping: 45 }} className={`app-entry ${open ? "open" : ""}`}>
                <button className="table-row app-row" onClick={() => setExpanded(open ? null : app.key)}>
                  <span className="app-name">
                    <ChevronIcon className="chev" />
                    <span className={`cat-dot cat-${app.category}`} />
                    <span className="name-text">
                      {slots.has(app.key) && (
                        <span className="series-swatch" style={{ background: `var(--series-${slots.get(app.key)})` }} title="Shown in the chart above" />
                      )}
                      {app.displayName}
                      {app.processCount > 1 && <span className="count">{app.processCount}</span>}
                    </span>
                    <span className="row-bar" style={{ width: `${(metric(app, sort) / max) * 100}%` }} />
                  </span>
                  <span className={`num ${sort === "cpu" ? "strong" : ""}`}>{pct(app.cpu, 1)}</span>
                  <span className={`num ${sort === "memory" ? "strong" : ""}`}>{bytes(app.memory)}</span>
                  <span className={`num ${sort === "virtualMemory" ? "strong" : ""}`}>{bytes(app.virtualMemory)}</span>
                  <span className={`num ${sort === "disk" ? "strong" : ""}`}>{rate(app.diskRead + app.diskWrite)}</span>
                </button>

                <AnimatePresence initial={false}>
                  {open && (
                    <motion.div
                      className="app-detail"
                      initial={{ height: 0, opacity: 0 }}
                      animate={{ height: "auto", opacity: 1 }}
                      exit={{ height: 0, opacity: 0 }}
                      transition={{ duration: 0.22 }}
                    >
                      <div className="app-detail-inner">
                        <div className="app-summary-row">
                          <p className="app-summary">{app.summary}</p>
                          <button className="ask-ai" onClick={() => onAskAi({ appKey: app.key })}>
                            <SparkleIcon width={13} height={13} /> Ask AI about {app.displayName}
                          </button>
                        </div>
                        {app.description && <p className="muted">{app.description}</p>}
                        {app.tip && <p className="tip">💡 {app.tip}</p>}
                        <p className="muted small">
                          {pct(ratio(app.memory, total), 1)} of your RAM · category: {app.category}
                        </p>
                        <AppOverTime app={app} history={history} />
                        <ProcessTable app={app} />
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>
              </motion.div>
            );
          })}
        </AnimatePresence>
        {apps.length === 0 && <p className="empty">No app matches “{query}”.</p>}
      </div>
    </div>
  );
}

function AppsOverTime({ history, apps, keys, slots, sort }: {
  history: HistoryPoint[];
  apps: AppGroup[];
  keys: string[];
  slots: Map<string, number>;
  sort: SortKey;
}) {
  const idx = SAMPLE_INDEX[sort];
  const series: Series[] = useMemo(
    () =>
      keys.map((key) => ({
        id: key,
        label: apps.find((a) => a.key === key)?.displayName ?? key,
        color: `var(--series-${slots.get(key)})`,
        values: history.map((h) => h.apps[key]?.[idx] ?? null) as (number | null)[],
      })).concat({
        // The overall figure, in neutral grey so the apps keep the colours.
        id: "__total",
        label: sort === "virtualMemory" ? "All apps" : "Whole PC",
        color: "var(--series-total)",
        values: history.map((h) => wholePc(h, sort)),
      }),
    [keys, slots, history, idx, apps, sort],
  );
  const minutes = history.length > 1 ? Math.max(1, Math.round((history[history.length - 1].t - history[0].t) / 60000)) : 0;
  return (
    <section className="card apps-chart">
      <header className="card-head">
        <div>
          <h2>{CHART_TITLE[sort]} over time</h2>
          <p className="muted small">
            The whole PC and the {keys.length} biggest apps by {SORTS.find((s) => s.key === sort)?.label.toLowerCase()}
            {minutes > 0 ? `, over the last ${minutes} min` : ""} — since Vigil opened, up to 10 minutes. Hover to compare.
          </p>
        </div>
      </header>
      {history.length < 3 || series.length === 0 ? (
        <p className="empty">Collecting a few measurements…</p>
      ) : (
        <LineChart
          series={series}
          times={history.map((h) => h.t)}
          format={FORMAT[sort]}
          binary={sort === "memory" || sort === "virtualMemory"}
          height={200}
          label={`${CHART_TITLE[sort]} over time for ${series.map((s) => s.label).join(", ")}`}
        />
      )}
    </section>
  );
}

/** One app's processor and memory over time, in the measure colours. */
function AppOverTime({ app, history }: { app: AppGroup; history: HistoryPoint[] }) {
  const times = history.map((h) => h.t);
  if (history.length < 3) return null;
  const pick = (i: number) => history.map((h) => h.apps[app.key]?.[i] ?? null);
  return (
    <div className="app-charts">
      <div>
        <h4><span className="metric-dot" style={{ background: "var(--m-cpu)" }} />Processor</h4>
        <LineChart
          series={[
            { id: "cpu", label: app.displayName, color: "var(--m-cpu)", values: pick(0) },
            { id: "total", label: "Whole PC", color: "var(--series-total)", values: history.map((h) => h.cpu) },
          ]}
          times={times}
          format={FORMAT.cpu}
          height={120}
          label={`${app.displayName}: processor use over time`}
        />
      </div>
      <div>
        <h4><span className="metric-dot" style={{ background: "var(--m-memory)" }} />Memory</h4>
        <LineChart
          series={[
            { id: "memory", label: app.displayName, color: "var(--m-memory)", values: pick(1) },
            { id: "total", label: "Whole PC", color: "var(--series-total)", values: history.map((h) => h.memoryUsed) },
          ]}
          times={times}
          format={FORMAT.memory}
          binary
          height={120}
          label={`${app.displayName}: memory use over time`}
        />
      </div>
    </div>
  );
}

interface PendingEnd {
  pids: number[];
  tree: boolean;
  title: string;
  detail: string;
}

function ProcessTable({ app }: { app: AppGroup }) {
  const [showAll, setShowAll] = useState(false);
  const [pending, setPending] = useState<PendingEnd | null>(null);
  const [result, setResult] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const rows = showAll ? app.processes : app.processes.slice(0, 15);
  const hasChildren = (pid: number) => app.processes.some((p) => p.parentPid === pid);
  const roots = app.processes.filter((p) => p.depth === 0).map((p) => p.pid);

  const confirm = async () => {
    if (!pending) return;
    setBusy(true);
    const report = await endProcesses(pending.pids, pending.tree);
    setResult(describeReport(report));
    setPending(null);
    setBusy(false);
  };

  return (
    <>
      <div className="proc-actions">
        <button
          className="btn danger-ghost"
          onClick={() =>
            setPending({
              pids: roots,
              tree: true,
              title: `End ${app.displayName}?`,
              detail: `All ${app.processCount} of its processes will be closed. Unsaved work in ${app.displayName} will be lost.`,
            })
          }
        >
          End task
        </button>
        {result && <span className="muted small">{result}</span>}
      </div>
      <div className="proc-table">
        <div className="proc-row proc-header">
          <span>Process</span>
          <span className="num">PID</span>
          <span className="num">CPU</span>
          <span className="num">Memory</span>
          <span>Command line</span>
          <span />
        </div>
        {rows.map((p) => (
          <div key={p.pid} className="proc-row" title={p.exe ?? undefined}>
            <span className="ellipsis proc-name" style={{ paddingLeft: Math.min(p.depth, 6) * 16 }}>
              {p.depth > 0 && <span className="tree-elbow">└</span>}
              {p.name}
            </span>
            <span className="num mono">{p.pid}</span>
            <span className="num">{pct(p.cpu, 1)}</span>
            <span className="num">{bytes(p.memory)}</span>
            <span
              className="ellipsis mono cmdline"
              title={p.commandLine ? `${p.commandLine}\n\nClick to copy` : "Not available (protected process)"}
              onClick={() => p.commandLine && navigator.clipboard.writeText(p.commandLine)}
            >
              {p.commandLine || "—"}
            </span>
            <span className="proc-buttons">
              <button
                className="mini-btn danger"
                onClick={() =>
                  setPending({ pids: [p.pid], tree: false, title: `End ${p.name}?`, detail: `Process ${p.pid} will be closed immediately.` })
                }
              >
                End
              </button>
              {hasChildren(p.pid) && (
                <button
                  className="mini-btn danger"
                  onClick={() =>
                    setPending({
                      pids: [p.pid],
                      tree: true,
                      title: `End ${p.name} and everything it started?`,
                      detail: `Process ${p.pid} and all its child processes will be closed immediately.`,
                    })
                  }
                >
                  End tree
                </button>
              )}
            </span>
          </div>
        ))}
        {app.processes.length > rows.length && (
          <button className="link small more-procs" onClick={() => setShowAll(true)}>
            Show {app.processes.length - rows.length} more processes
          </button>
        )}
      </div>

      <AnimatePresence>
        {pending && (
          <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setPending(null)}>
            <motion.div className="modal" initial={{ scale: 0.96, y: 10 }} animate={{ scale: 1, y: 0 }} exit={{ scale: 0.96, y: 10 }} onClick={(e) => e.stopPropagation()}>
              <h2>{pending.title}</h2>
              <p className="muted">{pending.detail} Protected Windows processes are never ended.</p>
              <div className="modal-actions">
                <button className="btn ghost" onClick={() => setPending(null)}>Cancel</button>
                <button className="btn danger" disabled={busy} onClick={confirm}>{busy ? "Ending…" : "End"}</button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
