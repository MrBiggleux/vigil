import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { source } from "../lib/backend";
import { useMoved } from "../hooks/useMoved";
import { LineChart, type Series } from "../components/LineChart";
import type { AppHistory, HistoryPoint } from "../hooks/useReport";
import { ChevronIcon, SearchIcon, SparkleIcon } from "../components/Icons";
import type { RequestAi } from "../App";
import { describeReport, endProcesses } from "../lib/control";
import { InfoTip } from "../components/InfoTip";
import { barFill, bytes, num, pct, rate, ratio } from "../lib/format";
import type { AppGroup, NetUsage, ProcessDetails, ProcessInfo, Report } from "../lib/types";
import { useT, type Messages } from "../i18n";
import { bgFigures, bgLabel, bgTip, shortDuration } from "../lib/background";
import "./background.css";
import "./proctable.css";
import { IdentityCard } from "../components/IdentityCard";
import { identityApi, previewExe, setPreviewApps, useIdentityFlags, type ExeIdentity } from "../lib/identity";
import { isDesktop } from "../lib/backend";
import { gridTemplate, minRowWidth, sortRows, useColumnWidths, useProcSort, type ProcColumn } from "../lib/procTable";

type Scope = "all" | "mine" | "background";
const SCOPES: Scope[] = ["all", "mine", "background"];

type SortKey = "memory" | "cpu" | "virtualMemory" | "disk" | "network";

const SORTS: SortKey[] = ["memory", "cpu", "virtualMemory", "disk", "network"];

/**
 * The figure an app is sorted and charted by. Network: bytes/s when Windows'
 * network trace runs (`perApp`), otherwise its open connections.
 */
function metric(a: AppGroup, key: SortKey, perApp = true): number {
  if (key === "disk") return a.diskRead + a.diskWrite;
  if (key === "network") return perApp ? a.net.received + a.net.sent : a.net.connections;
  return a[key];
}

/** Position of each measure in a history sample (`AppSample`). */
const SAMPLE_INDEX: Record<SortKey, number> = { cpu: 0, memory: 1, virtualMemory: 2, disk: 3, network: 4 };
const CONNECTIONS_INDEX = 5;
const FORMAT: Record<SortKey, (v: number) => string> = {
  cpu: (v) => pct(v, v < 10 ? 1 : 0),
  memory: (v) => bytes(v),
  virtualMemory: (v) => bytes(v),
  disk: (v) => rate(v),
  network: (v) => rate(v),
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
      return h.virtualAll;
    case "network":
      return h.netPerApp ? h.net : h.connections;
  }
}

/** A network cell: the rate, or the open connections when rates aren't measured. */
function netCell(net: NetUsage, perApp: boolean, m: Messages["apps"]): string {
  if (perApp) return net.received + net.sent > 0 ? rate(net.received + net.sent) : "—";
  return net.connections > 0 ? m.connections(net.connections) : "—";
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

export function Apps({ report, history, appHistory, onAskAi }: { report: Report; history: HistoryPoint[]; appHistory: AppHistory; onAskAi: RequestAi }) {
  const t = useT();
  const m = t.apps;
  const [sort, setSort] = useState<SortKey>("memory");
  const [query, setQuery] = useState("");
  const [expanded, setExpanded] = useState<string | null>(null);
  // Your own apps, or the work done for you in the background (IT, Windows).
  const [scope, setScope] = useState<Scope>("all");
  // React tip: useDeferredValue keeps typing snappy while the list re-renders.
  const deferredQuery = useDeferredValue(query);

  // Paused sorting: rows keep the order they had, so they stop jumping around
  // while you read or click. Choosing a sort still re-sorts once.
  const [paused, setPaused] = useState(false);
  const perApp = report.network.perApp;
  const [resorts, setResorts] = useState(0);
  const flagList = useIdentityFlags();
  const flagged = useMemo(() => new Map(flagList.map((f) => [f.key, f.reason])), [flagList]);
  // Preview only: the simulated identity cards are built from the simulated apps.
  const latestApps = useRef(report.apps);
  latestApps.current = report.apps;
  useEffect(() => {
    if (isDesktop) return;
    setPreviewApps((key) => {
      const a = latestApps.current.find((x) => x.key === key);
      return a ? { name: a.displayName, description: a.description } : null;
    });
  }, []);
  const frozen = useRef<{ order: Map<string, number>; resorts: number }>({ order: new Map(), resorts: -1 });

  // React tip: useMemo is like a pure Angular pipe — recomputed only when inputs change.
  const apps = useMemo(() => {
    const q = deferredQuery.trim().toLowerCase();
    const sorted = report.apps
      .filter((a) => !q || a.displayName.toLowerCase().includes(q) || a.key.includes(q))
      .filter((a) => scope === "all" || (scope === "background") === !!a.background)
      .sort((a, b) => metric(b, sort, perApp) - metric(a, sort, perApp));
    const keep = frozen.current;
    if (!paused || keep.resorts !== resorts) {
      // Remember this order (a ref: it changes nothing on screen by itself).
      frozen.current = { order: new Map(sorted.map((a, i) => [a.key, i])), resorts };
      return sorted.slice(0, 60);
    }
    // Known apps in their remembered order; newcomers after them, by size.
    const rank = (a: AppGroup) => keep.order.get(a.key) ?? Number.MAX_SAFE_INTEGER;
    return [...sorted].sort((a, b) => rank(a) - rank(b)).slice(0, 60);
  }, [report.apps, sort, deferredQuery, paused, resorts, perApp, scope]);

  const max = Math.max(1, ...apps.map((a) => metric(a, sort, perApp)));
  const moved = useMoved(`${expanded}|${apps.map((a) => a.key).join("|")}`);

  const charted = useMemo(
    () => apps.slice(0, SLOTS).filter((a) => metric(a, sort, perApp) > 0).map((a) => a.key),
    [apps, sort, perApp],
  );
  const slots = useStableSlots(charted);
  const total = report.memory.total;

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{m.title}</h1>
          <p className="muted">{m.intro(report.apps.length, report.apps.reduce((n, app) => n + app.processCount, 0))}</p>
        </div>
      </header>

      <div className="toolbar">
        <label className="search">
          <SearchIcon />
          <input placeholder={m.search} value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <div className="segmented">
          {SORTS.map((key) => (
            <button
              key={key}
              className={sort === key ? "on" : ""}
              onClick={() => {
                setSort(key);
                setResorts((n) => n + 1);
              }}
            >
              {m.sorts[key]}
            </button>
          ))}
        </div>
        <button
          className={`btn sort-pause ${paused ? "on" : ""}`}
          aria-pressed={paused}
          onClick={() => setPaused((p) => !p)}
          title={paused ? m.resumeTip : m.pauseTip}
        >
          {paused ? m.resume : m.pause}
        </button>
        <div className="segmented bg-scope" title={t.background.filterTip}>
          {SCOPES.map((s) => (
            <button key={s} className={scope === s ? "on" : ""} onClick={() => setScope(s)}>
              {t.background.filters[s]}
            </button>
          ))}
        </div>
      </div>

      <BackgroundBanner report={report} />

      <AppsOverTime history={history} appHistory={appHistory} apps={apps} keys={charted} slots={slots} sort={sort} perApp={perApp} />

      <div className="table card">
        <div className="table-row table-header">
          <span>{m.columns.app}</span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-cpu)", background: "var(--m-cpu)" } as React.CSSProperties} /> {m.columns.processor} <InfoTip text={m.columns.processorTip} />
          </span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-memory)", background: "var(--m-memory)" } as React.CSSProperties} /> {m.columns.memory} <InfoTip text={m.columns.memoryTip} />
          </span>
          <span className="num">
            <span className="metric-dot hollow" style={{ "--metric": "var(--m-memory)", background: "var(--m-memory)" } as React.CSSProperties} /> {m.columns.virtual} <InfoTip text={m.columns.virtualTip} />
          </span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-disk)", background: "var(--m-disk)" } as React.CSSProperties} /> {m.columns.disk} <InfoTip text={m.columns.diskTip} />
          </span>
          <span className="num">
            <span className="metric-dot" style={{ "--metric": "var(--m-net)", background: "var(--m-net)" } as React.CSSProperties} /> {m.columns.network}{" "}
            <InfoTip text={perApp ? m.columns.networkTip : m.columns.networkConnectionsTip} />
          </span>
        </div>

        <AnimatePresence initial={false}>
          {apps.map((app) => {
            const open = expanded === app.key;
            return (
              <motion.div key={app.key} layout={moved ? "position" : false} transition={{ type: "spring", stiffness: 500, damping: 45 }} className={`app-entry ${open ? "open" : ""}`}>
                <button className="table-row app-row" onClick={() => setExpanded(open ? null : app.key)}>
                  <span className="app-name">
                    <ChevronIcon className="chev" />
                    <span className={`cat-dot cat-${app.category}`} />
                    <span className="name-text">
                      {slots.has(app.key) && (
                        <span className="series-swatch" style={{ background: `var(--series-${slots.get(app.key)})` }} title={m.inChart} />
                      )}
                      {app.displayName}
                      {app.processCount > 1 && <span className="count">{app.processCount}</span>}
                      {flagged.has(app.key) && (
                        <span className="id-pill" title={flagged.get(app.key)}>{t.identity.caution.pill}</span>
                      )}
                      {app.background && (
                        <span
                          className={`bg-pill ${app.background.activity !== "service" ? "forced" : ""}`}
                          title={bgTip(app.background, t)}
                        >
                          {app.background.activity === "service"
                            ? t.background.pill
                            : t.background.activities[app.background.activity].name}
                        </span>
                      )}
                    </span>
                    <span className="row-bar" style={barFill((metric(app, sort, perApp) / max) * 100)} />
                  </span>
                  <span className={`num ${sort === "cpu" ? "strong" : ""}`}>{pct(app.cpu, 1)}</span>
                  <span className={`num ${sort === "memory" ? "strong" : ""}`}>{bytes(app.memory)}</span>
                  <span className={`num ${sort === "virtualMemory" ? "strong" : ""}`}>{bytes(app.virtualMemory)}</span>
                  <span className={`num ${sort === "disk" ? "strong" : ""}`}>{rate(app.diskRead + app.diskWrite)}</span>
                  <span
                    className={`num ${sort === "network" ? "strong" : ""}`}
                    title={perApp ? m.netDetail(rate(app.net.received), rate(app.net.sent), app.net.connections) : undefined}
                  >
                    {netCell(app.net, perApp, m)}
                  </span>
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
                            <SparkleIcon width={13} height={13} /> {m.askAbout(app.displayName)}
                          </button>
                        </div>
                        <IdentityCard appKey={app.key} />
                        {app.tip && <p className="tip">💡 {app.tip}</p>}
                        <p className="muted small">
                          {m.ramShare(pct(ratio(app.memory, total), 1), m.categories[app.category])}
                        </p>
                        <AppOverTime app={app} history={history} appHistory={appHistory} perApp={perApp} />
                        <ProcessTable app={app} perApp={perApp} />
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>
              </motion.div>
            );
          })}
        </AnimatePresence>
        {apps.length === 0 && <p className="empty">{scope === "background" && !query ? t.background.noneHere : m.noMatch(query)}</p>}
      </div>
    </div>
  );
}

/**
 * Background work forced on the PC right now (an episode: ≥ 25 % of the
 * processor or 30 MB/s of disk for 30 s or more). Shown above the list so the
 * slowdown has a name.
 */
function BackgroundBanner({ report }: { report: Report }) {
  const t = useT();
  const ep = report.background?.episode;
  return (
    <AnimatePresence initial={false}>
      {ep && (
        <motion.div
          className="bg-banner"
          initial={{ opacity: 0, y: -6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -6 }}
          transition={{ duration: 0.2 }}
        >
          <span className="bg-banner-dot" aria-hidden key={ep.from} />
          <div>
            <strong>{t.background.now(`${bgLabel(ep.main, t)} (${ep.process})`, bgFigures(ep.cpu, ep.disk, t), shortDuration(report.timestampMs - ep.from))}</strong>
            <small>{t.background.nowHint}</small>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

function AppsOverTime({ history, appHistory, apps, keys, slots, sort, perApp }: {
  history: HistoryPoint[];
  appHistory: AppHistory;
  apps: AppGroup[];
  keys: string[];
  slots: Map<string, number>;
  sort: SortKey;
  perApp: boolean;
}) {
  const t = useT();
  // Without per-app bytes, the network chart shows connections.
  const connections = sort === "network" && !perApp;
  const idx = connections ? CONNECTIONS_INDEX : SAMPLE_INDEX[sort];
  const series: Series[] = useMemo(
    () =>
      keys.map((key) => ({
        id: key,
        label: apps.find((a) => a.key === key)?.displayName ?? key,
        color: `var(--series-${slots.get(key)})`,
        values: appHistory.values(key, idx, history.length),
      })).concat({
        // The overall figure, in neutral grey so the apps keep the colours.
        id: "__total",
        label: sort === "virtualMemory" || connections ? t.common.chart.allApps : t.common.chart.wholePc,
        color: "var(--series-total)",
        values: history.map((h) => wholePc(h, sort)),
      }),
    [keys, slots, history, appHistory, idx, apps, sort, t, connections],
  );
  const minutes = history.length > 1 ? Math.max(1, Math.round((history[history.length - 1].t - history[0].t) / 60000)) : 0;
  return (
    <section className="card apps-chart">
      <header className="card-head">
        <div>
          <h2>{connections ? t.apps.chart.connectionsTitle : t.apps.chart.titles[sort]}</h2>
          <p className="muted small">{t.apps.chart.intro(keys.length, t.apps.sortsInline[sort], minutes)}</p>
        </div>
      </header>
      {history.length < 3 || series.length === 0 ? (
        <p className="empty">{t.apps.chart.collecting}</p>
      ) : (
        <LineChart
          series={series}
          times={history.map((h) => h.t)}
          format={connections ? (v) => num(v, Number.isInteger(v) ? 0 : 1) : FORMAT[sort]}
          binary={sort === "memory" || sort === "virtualMemory"}
          height={200}
          label={t.apps.chart.label(t.apps.chart.titles[sort], series.map((s) => s.label).join(", "))}
        />
      )}
    </section>
  );
}

/** One app's processor and memory over time, in the measure colours. */
function AppOverTime({ app, history, appHistory, perApp }: { app: AppGroup; history: HistoryPoint[]; appHistory: AppHistory; perApp: boolean }) {
  const t = useT();
  const times = history.map((h) => h.t);
  if (history.length < 3) return null;
  const pick = (i: number) => appHistory.values(app.key, i, history.length);
  const net = perApp ? pick(4) : [];
  return (
    <div className="app-charts">
      <div>
        <h4><span className="metric-dot" style={{ background: "var(--m-cpu)" }} />{t.apps.chart.processor}</h4>
        <LineChart
          series={[
            { id: "cpu", label: app.displayName, color: "var(--m-cpu)", values: pick(0) },
            { id: "total", label: t.common.chart.wholePc, color: "var(--series-total)", values: history.map((h) => h.cpu) },
          ]}
          times={times}
          format={FORMAT.cpu}
          // With the whole PC on it, the scale is a percentage: never above 100 %.
          max={Math.max(...history.map((h) => h.cpu)) > 50 ? 100 : undefined}
          height={120}
          label={t.apps.chart.appCpuLabel(app.displayName)}
        />
      </div>
      <div>
        <h4><span className="metric-dot" style={{ background: "var(--m-memory)" }} />{t.apps.chart.memory}</h4>
        <LineChart
          series={[
            { id: "memory", label: app.displayName, color: "var(--m-memory)", values: pick(1) },
            { id: "total", label: t.common.chart.wholePc, color: "var(--series-total)", values: history.map((h) => h.memoryUsed) },
          ]}
          times={times}
          format={FORMAT.memory}
          binary
          height={120}
          label={t.apps.chart.appMemoryLabel(app.displayName)}
        />
      </div>
      {perApp && net.some((v) => (v ?? 0) > 0) && (
        <div>
          <h4><span className="metric-dot" style={{ background: "var(--m-net)" }} />{t.apps.chart.network}</h4>
          <LineChart
            series={[
              { id: "net", label: app.displayName, color: "var(--m-net)", values: net },
              { id: "total", label: t.common.chart.wholePc, color: "var(--series-total)", values: history.map((h) => h.net) },
            ]}
            times={times}
            format={FORMAT.network}
            height={120}
            label={t.apps.chart.appNetworkLabel(app.displayName)}
          />
        </div>
      )}
    </div>
  );
}

/**
 * Paths and command lines of an app's processes. The live report leaves them out
 * (kilobytes per browser tab, every second), so they are asked for once when the
 * table opens, and again only when a process starts or ends.
 *
 * React tip: the effect depends on a string built from the PIDs, not on the array,
 * which is new at every report: the request only goes out when the set really changes.
 */
function useProcessDetails(processes: ProcessInfo[]): Map<number, ProcessDetails> {
  const [details, setDetails] = useState<Map<number, ProcessDetails>>(() => new Map());
  const pids = processes.map((p) => p.pid).join(",");
  useEffect(() => {
    let live = true;
    const list = pids ? pids.split(",").map(Number) : [];
    source.processDetails(list).then((found) => live && setDetails(new Map(found.map((d) => [d.pid, d]))));
    return () => {
      live = false;
    };
  }, [pids]);
  return details;
}

/**
 * Description, publisher and signature of each process, for the tooltips.
 * Asked once per set of processes, like the command lines.
 */
function useExeIdentities(app: AppGroup): Map<number, ExeIdentity> {
  const [ids, setIds] = useState<Map<number, ExeIdentity>>(() => new Map());
  const pids = app.processes.map((p) => p.pid).join(",");
  useEffect(() => {
    let live = true;
    if (!isDesktop) {
      const one = previewExe(app.key);
      setIds(new Map(one ? app.processes.map((p) => [p.pid, { ...one, pid: p.pid }]) : []));
      return;
    }
    identityApi
      .exes(pids ? pids.split(",").map(Number) : [])
      .then((list) => live && setIds(new Map(list.map((x) => [x.pid, x]))))
      .catch(() => {});
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the pid list is the dependency
  }, [pids]);
  return ids;
}

function exeTip(exe: string | null | undefined, id: ExeIdentity | undefined, t: Messages): string | undefined {
  const s = t.identity.sign;
  const lines = [
    exe ?? null,
    id?.description ?? null,
    id?.company ? t.identity.tooltip.publisher(id.company) : null,
    id ? (id.signState === "signed" ? (id.signer ? s.signed(id.signer) : s.signedNoName) : s[id.signState]) : null,
  ].filter(Boolean);
  return lines.length ? lines.join("\n") : undefined;
}

interface PendingEnd {
  pids: number[];
  tree: boolean;
  title: string;
  detail: string;
}

function ProcessTable({ app, perApp }: { app: AppGroup; perApp: boolean }) {
  const t = useT();
  const pr = t.apps.proc;
  const [showAll, setShowAll] = useState(false);
  const [pending, setPending] = useState<PendingEnd | null>(null);
  const [result, setResult] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const details = useProcessDetails(app.processes);
  const exes = useExeIdentities(app);
  const { widths, resize, reset } = useColumnWidths();
  const { sort, toggle, clear } = useProcSort();
  // Sorted before cutting to 15, so "biggest first" shows the real biggest.
  const all = sortRows(
    app.processes.map((p) => ({ ...p, ...details.get(p.pid) })),
    sort,
    perApp,
  );
  const rows = showAll ? all : all.slice(0, 15);
  const tree = sort === null;

  // React tip: pointer capture keeps the drag going even when the cursor leaves
  // the thin handle; the width is saved once, when the button is released.
  const startResize = (e: React.PointerEvent<HTMLSpanElement>, column: ProcColumn) => {
    e.preventDefault();
    e.stopPropagation();
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const x0 = e.clientX;
    const w0 = widths[column];
    let last = w0;
    const move = (ev: PointerEvent) => {
      last = w0 + ev.clientX - x0;
      resize(column, last, false);
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      resize(column, last, true);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  };

  const header = (column: ProcColumn, label: string, numeric = false) => {
    const active = sort?.column === column;
    return (
      <span
        className={`proc-th ${numeric ? "num" : ""} ${active ? "sorted" : ""}`}
        role="columnheader"
        aria-sort={active ? (sort.desc ? "descending" : "ascending") : "none"}
      >
        <button type="button" className="proc-sort" onClick={() => toggle(column)} title={pr.sortHint}>
          <span className="ellipsis">{label}</span>
          {active && <span className="sort-arrow">{sort.desc ? "↓" : "↑"}</span>}
        </button>
        <span
          className="col-resizer"
          aria-hidden
          title={pr.resizeHint}
          onPointerDown={(e) => startResize(e, column)}
          onDoubleClick={() => reset(column)}
          onClick={(e) => e.stopPropagation()}
        />
      </span>
    );
  };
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
              title: pr.endAppTitle(app.displayName),
              detail: pr.endAppDetail(app.displayName, app.processCount),
            })
          }
        >
          {pr.endTask}
        </button>
        {result && <span className="muted small">{result}</span>}
        {!tree && (
          <button className="link small tree-order" onClick={clear}>
            {pr.treeOrder}
          </button>
        )}
      </div>
      <div className="proc-table" style={{ "--proc-cols": gridTemplate(widths), "--proc-min": `${minRowWidth(widths)}px` } as React.CSSProperties}>
        <div className="proc-row proc-header" role="row">
          {header("name", pr.process)}
          {header("pid", pr.pid, true)}
          {header("cpu", pr.cpu, true)}
          {header("memory", pr.memory, true)}
          {header("network", pr.network, true)}
          {header("commandLine", pr.commandLine)}
          <span />
        </div>
        {rows.map((p) => (
          <div key={p.pid} className="proc-row" title={exeTip(p.exe, exes.get(p.pid), t)}>
            <span className="proc-name-cell" style={{ paddingLeft: tree ? Math.min(p.depth, 6) * 16 : 0 }}>
              <span className="ellipsis proc-name">
                {tree && p.depth > 0 && <span className="tree-elbow">└</span>}
                {p.name}
              </span>
              {p.background && p.background.activity !== "service" && (
                <span className="bg-chain ellipsis" title={bgTip(p.background, t)}>
                  {p.background.via && p.background.via !== p.background.activity
                    ? t.background.launchedBy(t.background.activities[p.background.via].name)
                    : t.background.activities[p.background.activity].name}
                </span>
              )}
            </span>
            <span className="num mono">{p.pid}</span>
            <span className="num">{pct(p.cpu, 1)}</span>
            <span className="num">{bytes(p.memory)}</span>
            <span className="num">{netCell(p.net, perApp, t.apps)}</span>
            <span
              className="ellipsis mono cmdline"
              title={p.commandLine ? `${p.commandLine}\n\n${pr.clickToCopy}` : pr.notAvailable}
              onClick={() => p.commandLine && navigator.clipboard.writeText(p.commandLine)}
            >
              {p.commandLine || "—"}
            </span>
            <span className="proc-buttons">
              <button
                className="mini-btn danger"
                onClick={() =>
                  setPending({ pids: [p.pid], tree: false, title: pr.endOneTitle(p.name), detail: pr.endOneDetail(p.pid) })
                }
              >
                {pr.end}
              </button>
              {hasChildren(p.pid) && (
                <button
                  className="mini-btn danger"
                  onClick={() =>
                    setPending({
                      pids: [p.pid],
                      tree: true,
                      title: pr.endTreeTitle(p.name),
                      detail: pr.endTreeDetail(p.pid),
                    })
                  }
                >
                  {pr.endTree}
                </button>
              )}
            </span>
          </div>
        ))}
        {app.processes.length > rows.length && (
          <button className="link small more-procs" onClick={() => setShowAll(true)}>
            {pr.showMore(app.processes.length - rows.length)}
          </button>
        )}
      </div>

      <AnimatePresence>
        {pending && (
          <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setPending(null)}>
            <motion.div className="modal" initial={{ scale: 0.96, y: 10 }} animate={{ scale: 1, y: 0 }} exit={{ scale: 0.96, y: 10 }} onClick={(e) => e.stopPropagation()}>
              <h2>{pending.title}</h2>
              <p className="muted">{pending.detail} {pr.protectedNote}</p>
              <div className="modal-actions">
                <button className="btn ghost" onClick={() => setPending(null)}>{t.common.cancel}</button>
                <button className="btn danger" disabled={busy} onClick={confirm}>{busy ? pr.ending : pr.end}</button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
