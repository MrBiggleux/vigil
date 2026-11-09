import { motion } from "motion/react";
import { InfoTip } from "../components/InfoTip";
import { bytes, pct, ratio, share } from "../lib/format";
import type { Report } from "../lib/types";

interface Segment {
  id: string;
  label: string;
  value: number;
  explain: string;
}

/** A simplified, friendly take on RAMMap: where does the memory go? */
export function Memory({ report }: { report: Report }) {
  const m = report.memory;
  const c = m.commit;
  const kernel = c ? c.kernelPaged + c.kernelNonpaged : 0;
  const apps = Math.min(m.usedByApps, m.used);
  const other = Math.max(0, m.used - apps - kernel);

  const segments: Segment[] = [
    { id: "apps", label: "Apps", value: apps, explain: "Memory your apps are actively using (their working sets)." },
    ...(c ? [{ id: "kernel", label: "Windows & drivers", value: kernel, explain: "Memory used by Windows itself and hardware drivers." }] : []),
    { id: "other", label: "Other in use", value: other, explain: "Shared memory, compressed memory and system bookkeeping." },
    { id: "free", label: "Available", value: m.available, explain: "Ready for new work. Part of it may hold cached files, handed back instantly when needed." },
  ];

  const commitPct = c ? ratio(c.total, c.limit) : 0;
  const memoryApps = [...report.apps].sort((a, b) => b.memory - a.memory).slice(0, 10);
  const maxApp = Math.max(1, ...memoryApps.map((a) => Math.max(a.memory, a.virtualMemory)));

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Memory</h1>
          <p className="muted">
            You have {bytes(m.total)} of RAM. {pct(ratio(m.used, m.total))} is in use — {share(ratio(m.used, m.total))} of it.
          </p>
        </div>
      </header>

      <section className="card">
        <header className="card-head">
          <h2>
            Where your RAM goes <InfoTip text="Physical memory, split by who is using it. Similar to RAMMap's 'Use Counts' view, simplified." />
          </h2>
        </header>
        <div className="stack-bar">
          {segments.map((s) => (
            <motion.span
              key={s.id}
              className={`seg seg-${s.id}`}
              animate={{ width: `${ratio(s.value, m.total)}%` }}
              transition={{ type: "spring", stiffness: 120, damping: 24 }}
              title={`${s.label}: ${bytes(s.value)}`}
            />
          ))}
        </div>
        <div className="legend">
          {segments.map((s) => (
            <div key={s.id} className="legend-item">
              <span className={`swatch seg-${s.id}`} />
              <div>
                <div className="legend-top">
                  <strong>{s.label}</strong>
                  <span>{bytes(s.value)}</span>
                </div>
                <p className="muted small">{s.explain}</p>
              </div>
            </div>
          ))}
        </div>
      </section>

      <div className="two-col">
        {c ? (
          <section className="card">
            <header className="card-head">
              <h2>
                Virtual memory (commit) <InfoTip text="Total memory apps have reserved. Windows must be able to back every reservation with RAM or the page file." />
              </h2>
            </header>
            <div className="commit-bar">
              <motion.span className="commit-fill" animate={{ width: `${commitPct}%` }} transition={{ type: "spring", stiffness: 120, damping: 24 }} />
              <span className="commit-marker" style={{ left: `${ratio(m.total, c.limit)}%` }} title="Size of your RAM" />
            </div>
            <div className="commit-legend">
              <span>{bytes(c.total)} reserved</span>
              <span className="muted">RAM {bytes(m.total)} + page file {bytes(Math.max(0, c.limit - m.total))} = limit {bytes(c.limit)}</span>
            </div>
            <p className="explain">
              {commitPct < 70
                ? "Plenty of headroom: apps can reserve more memory without trouble."
                : commitPct < 90
                  ? "Getting close to the limit. If it fills up, apps may fail to open or crash with 'out of memory' errors."
                  : "Almost at the limit. Close apps now to avoid crashes."}{" "}
              The marker shows the size of your RAM: anything reserved beyond it can only live in the page file.
            </p>
            <dl className="facts">
              <div><dt>Peak since start-up</dt><dd>{bytes(c.peak)}</dd></div>
              <div><dt>File cache</dt><dd>{bytes(c.systemCache)}</dd></div>
              <div><dt>Threads</dt><dd>{c.threadCount.toLocaleString("en")}</dd></div>
              <div><dt>Handles</dt><dd>{c.handleCount.toLocaleString("en")}</dd></div>
            </dl>
          </section>
        ) : (
          <section className="card">
            <header className="card-head"><h2>Swap</h2></header>
            <p className="explain">
              {bytes(m.swapUsed)} of {bytes(m.swapTotal)} of swap is in use. Swap is disk space used as overflow when RAM runs short.
              Detailed virtual memory figures are available on Windows.
            </p>
          </section>
        )}

        <section className="card">
          <header className="card-head">
            <h2>
              Biggest memory users <InfoTip text="Solid bar: physical memory (RAM) in use. Light bar: memory reserved (virtual)." />
            </h2>
          </header>
          <ul className="mem-list">
            {memoryApps.map((a) => (
              <motion.li key={a.key} layout transition={{ type: "spring", stiffness: 400, damping: 40 }}>
                <div className="mem-list-top">
                  <span><span className={`cat-dot cat-${a.category}`} /> {a.displayName}</span>
                  <span className="muted">{bytes(a.memory)}</span>
                </div>
                <div className="mem-track">
                  <span className="mem-virt" style={{ width: `${(a.virtualMemory / maxApp) * 100}%` }} />
                  <span className="mem-phys" style={{ width: `${(a.memory / maxApp) * 100}%` }} />
                </div>
              </motion.li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
