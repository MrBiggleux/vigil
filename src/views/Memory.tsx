import { motion } from "motion/react";
import { InfoTip } from "../components/InfoTip";
import { useMoved } from "../hooks/useMoved";
import { barFill, bytes, pct, ratio, share } from "../lib/format";
import type { Report } from "../lib/types";
import { intlTag, useT } from "../i18n";
import { MemoryOptimizer } from "../components/MemoryOptimizer";

interface Segment {
  id: string;
  label: string;
  value: number;
  explain: string;
}

/** A simplified, friendly take on RAMMap: where does the memory go? */
export function Memory({ report }: { report: Report }) {
  const t = useT().memory;
  const sg = t.segments;
  const m = report.memory;
  const c = m.commit;
  const kernel = c ? c.kernelPaged + c.kernelNonpaged : 0;
  const apps = Math.min(m.usedByApps, m.used);
  const other = Math.max(0, m.used - apps - kernel);

  const segments: Segment[] = [
    { id: "apps", value: apps, ...sg.apps },
    ...(c ? [{ id: "kernel", value: kernel, ...sg.kernel }] : []),
    { id: "other", value: other, ...sg.other },
    { id: "free", value: m.available, ...sg.free },
  ];

  const commitPct = c ? ratio(c.total, c.limit) : 0;
  const memoryApps = [...report.apps].sort((a, b) => b.memory - a.memory).slice(0, 10);
  const maxApp = Math.max(1, ...memoryApps.map((a) => Math.max(a.memory, a.virtualMemory)));
  const moved = useMoved(memoryApps.map((a) => a.key).join("|"));

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{t.title}</h1>
          <p className="muted">{t.intro(bytes(m.total), pct(ratio(m.used, m.total)), share(ratio(m.used, m.total)))}</p>
        </div>
      </header>

      <section className="card">
        <header className="card-head">
          <h2>
            {t.whereTitle} <InfoTip text={t.whereTip} />
          </h2>
        </header>
        <div className="stack-bar">
          {segments.map((s, i) => {
            // Each segment is a full-width layer moved and scaled into place: a
            // transform animates without laying the page out again (a width would).
            const start = segments.slice(0, i).reduce((sum, x) => sum + ratio(x.value, m.total), 0);
            const f = Math.max(0, Math.min(100 - start, ratio(s.value, m.total))) / 100;
            return (
              <span
                key={s.id}
                className={`seg seg-${s.id}`}
                style={{ transform: `translateX(${start.toFixed(3)}%) scaleX(${f.toFixed(4)})` }}
                title={`${s.label}: ${bytes(s.value)}`}
              />
            );
          })}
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

      <MemoryOptimizer />

      <div className="two-col">
        {c ? (
          <section className="card">
            <header className="card-head">
              <h2>
                {t.commit.title} <InfoTip text={t.commit.tip} />
              </h2>
            </header>
            <div className="commit-bar">
              <span className="commit-fill" style={barFill(commitPct)} />
              <span className="commit-marker" style={{ left: `${ratio(m.total, c.limit)}%` }} title={t.commit.ramMarker} />
            </div>
            <div className="commit-legend">
              <span>{t.commit.reserved(bytes(c.total))}</span>
              <span className="muted">{t.commit.formula(bytes(m.total), bytes(Math.max(0, c.limit - m.total)), bytes(c.limit))}</span>
            </div>
            <p className="explain">
              {commitPct < 70
                ? t.commit.plenty
                : commitPct < 90
                  ? t.commit.close
                  : t.commit.almost}{" "}
              {t.commit.marker}
            </p>
            <dl className="facts">
              <div><dt>{t.commit.peak}</dt><dd>{bytes(c.peak)}</dd></div>
              <div><dt>{t.commit.fileCache}</dt><dd>{bytes(c.systemCache)}</dd></div>
              <div><dt>{t.commit.threads}</dt><dd>{c.threadCount.toLocaleString(intlTag())}</dd></div>
              <div><dt>{t.commit.handles}</dt><dd>{c.handleCount.toLocaleString(intlTag())}</dd></div>
            </dl>
          </section>
        ) : (
          <section className="card">
            <header className="card-head"><h2>{t.swap.title}</h2></header>
            <p className="explain">
              {t.swap.text(bytes(m.swapUsed), bytes(m.swapTotal))}
            </p>
          </section>
        )}

        <section className="card">
          <header className="card-head">
            <h2>
              {t.biggest.title} <InfoTip text={t.biggest.tip} />
            </h2>
          </header>
          <ul className="mem-list">
            {memoryApps.map((a) => (
              <motion.li key={a.key} layout={moved ? "position" : false} transition={{ type: "spring", stiffness: 400, damping: 40 }}>
                <div className="mem-list-top">
                  <span><span className={`cat-dot cat-${a.category}`} /> {a.displayName}</span>
                  <span className="muted">{bytes(a.memory)}</span>
                </div>
                <div className="mem-track">
                  <span className="mem-virt" style={barFill((a.virtualMemory / maxApp) * 100)} />
                  <span className="mem-phys" style={barFill((a.memory / maxApp) * 100)} />
                </div>
              </motion.li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
