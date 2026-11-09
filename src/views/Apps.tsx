import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useMemo, useState } from "react";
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
            Memory <InfoTip text="RAM used by the app and the helper processes it started (private working set) — the same figure as Task Manager." />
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
