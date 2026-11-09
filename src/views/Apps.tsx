import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useMemo, useState } from "react";
import { ChevronIcon, SearchIcon, SparkleIcon } from "../components/Icons";
import type { RequestAi } from "../App";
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

export function Apps({ report, onAskAi }: { report: Report; onAskAi: RequestAi }) {
  const [sort, setSort] = useState<SortKey>("memory");
  const [query, setQuery] = useState("");
  const [expanded, setExpanded] = useState<string | null>(null);
  // React tip: useDeferredValue keeps typing snappy while the list re-renders.
  const deferredQuery = useDeferredValue(query);

  // React tip: useMemo is like a pure Angular pipe — recomputed only when inputs change.
  const apps = useMemo(() => {
    const q = deferredQuery.trim().toLowerCase();
    return report.apps
      .filter((a) => !q || a.displayName.toLowerCase().includes(q) || a.key.includes(q))
      .sort((a, b) => metric(b, sort) - metric(a, sort))
      .slice(0, 60);
  }, [report.apps, sort, deferredQuery]);

  const max = Math.max(1, ...apps.map((a) => metric(a, sort)));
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
            <button key={s.key} className={sort === s.key ? "on" : ""} onClick={() => setSort(s.key)}>
              {s.label}
            </button>
          ))}
        </div>
      </div>

      <div className="table card">
        <div className="table-row table-header">
          <span>App</span>
          <span className="num">
            Processor <InfoTip text="Share of the whole processor this app uses right now." />
          </span>
          <span className="num">
            Memory <InfoTip text="Physical memory (RAM) the app occupies right now — its working set." />
          </span>
          <span className="num">
            Virtual <InfoTip text="Memory the app has reserved. It counts against the commit limit even when not in RAM." />
          </span>
          <span className="num">
            Disk <InfoTip text="Data read from and written to the drive each second." />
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

function ProcessTable({ app }: { app: AppGroup }) {
  const rows = app.processes.slice(0, 12);
  return (
    <div className="proc-table">
      <div className="proc-row proc-header">
        <span>PID</span>
        <span>Name</span>
        <span className="num">CPU</span>
        <span className="num">Memory</span>
        <span className="num">Virtual</span>
      </div>
      {rows.map((p) => (
        <div key={p.pid} className="proc-row" title={p.exe ?? undefined}>
          <span className="mono">{p.pid}</span>
          <span className="ellipsis">{p.name}</span>
          <span className="num">{pct(p.cpu, 1)}</span>
          <span className="num">{bytes(p.memory)}</span>
          <span className="num">{bytes(p.virtualMemory)}</span>
        </div>
      ))}
      {app.processes.length > rows.length && (
        <p className="muted small">…and {app.processes.length - rows.length} more processes.</p>
      )}
    </div>
  );
}
