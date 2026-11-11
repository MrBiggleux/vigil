import { AnimatePresence, motion } from "motion/react";
import type { ReactNode, SVGProps } from "react";
import { intlTag, useT } from "../i18n";
import { barFill } from "../lib/format";
import type { HealthArea, HealthCheck as Check, HealthReport, HealthStatus } from "../lib/health";
import "./health.css";

type P = SVGProps<SVGSVGElement>;
const svg = (p: P, children: ReactNode) => (
  <svg width={18} height={18} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" {...p}>
    {children}
  </svg>
);

/** One icon per area, drawn like the rest of Vigil's icons (24 px grid, 1.8 stroke). */
const ICONS: Record<HealthArea, (p: P) => ReactNode> = {
  disk: (p) => svg(p, <><rect x="3" y="5" width="18" height="14" rx="3" /><path d="M7 15h.01M11 15h6" /></>),
  space: (p) => svg(p, <><path d="M12 3a9 9 0 1 0 9 9h-9z" /><path d="M15 3.5A9 9 0 0 1 20.5 9H15z" /></>),
  battery: (p) => svg(p, <><rect x="2.5" y="7" width="17" height="10" rx="2.5" /><path d="M22 11v2M6 10.5v3M9.5 10.5v3" /></>),
  memory: (p) => svg(p, <><rect x="3" y="7" width="18" height="10" rx="2" /><path d="M7 7V4M12 7V4M17 7V4M7 20v-3M12 20v-3M17 20v-3" /></>),
  stability: (p) => svg(p, <path d="M3 12h4l2.5-6 4 12 2.5-6H21" />),
  windows: (p) => svg(p, <><rect x="3.5" y="3.5" width="7.5" height="7.5" rx="1" /><rect x="13" y="3.5" width="7.5" height="7.5" rx="1" /><rect x="3.5" y="13" width="7.5" height="7.5" rx="1" /><rect x="13" y="13" width="7.5" height="7.5" rx="1" /></>),
  restart: (p) => svg(p, <><path d="M20 12a8 8 0 1 1-2.3-5.6" /><path d="M20 4v4.5h-4.5" /></>),
  updates: (p) => svg(p, <><path d="M12 4v11M7.5 10.5 12 15l4.5-4.5" /><path d="M5 19.5h14" /></>),
  security: (p) => svg(p, <><path d="M12 3 5 6v5.5c0 4.5 3 8 7 9.5 4-1.5 7-5 7-9.5V6z" /><path d="m9 12 2 2 4-4" /></>),
  temperature: (p) => svg(p, <><path d="M10 4a2 2 0 1 1 4 0v9.5a4 4 0 1 1-4 0z" /><path d="M12 9v6" /></>),
};

const CalendarIcon = (p: P) => svg(p, <><rect x="3.5" y="5" width="17" height="15.5" rx="2.5" /><path d="M8 3v4M16 3v4M3.5 10h17M12 13.5v3l2 1" /></>);

/** Matches the status chips used elsewhere (calm / busy / hot). */
const TONE: Record<HealthStatus, string> = { good: "var(--calm)", watch: "var(--busy)", problem: "var(--hot)" };

function ago(ms: number): string {
  const rtf = new Intl.RelativeTimeFormat(intlTag(), { numeric: "auto" });
  const s = Math.round((ms - Date.now()) / 1000);
  if (Math.abs(s) < 60) return rtf.format(0, "minute");
  if (Math.abs(s) < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (Math.abs(s) < 86_400) return rtf.format(Math.round(s / 3600), "hour");
  return rtf.format(Math.round(s / 86_400), "day");
}

interface Props {
  report: HealthReport | null;
  loading: boolean;
  error: string | null;
  onRecheck: () => void;
  /** Opens the inventory group with the details. */
  onOpen: (group: string) => void;
}

/**
 * The health check at the top of System info: a verdict, the points that need
 * attention as cards, what to plan for, and everything in order as compact tiles.
 *
 * React tip: `layout` on the cards lets Motion slide them into their new place
 * when a re-check reorders them (a problem fixed moves down to "In order").
 */
export function HealthCheck({ report, loading, error, onRecheck, onOpen }: Props) {
  const t = useT().system.health;

  if (!report) {
    return (
      <section className="card health-hero health-loading">
        {error ? <p className="muted">{t.failed} {error}</p> : <><div className="scan-spinner" /><p className="muted">{t.checking}</p></>}
      </section>
    );
  }

  const attention = report.checks.filter((c) => c.status !== "good");
  const good = report.checks.filter((c) => c.status === "good");
  const anticipate = attention.filter((c) => c.anticipate);
  const problems = attention.filter((c) => c.status === "problem").length;

  return (
    <section className="health" aria-label={t.title}>
      <motion.div
        className={`card health-hero verdict-${report.verdict}`}
        style={{ "--tone": TONE[report.verdict] } as React.CSSProperties}
        initial={{ opacity: 0, y: 8 }}
        animate={{ opacity: 1, y: 0 }}
      >
        <div className="health-orb" aria-hidden key={report.verdict}>
          <span className="health-ring" />
          <span className="health-core">{report.verdict === "good" ? "✓" : report.verdict === "watch" ? "!" : "✕"}</span>
        </div>
        <div className="health-head">
          <span className="health-kicker">{t.title}</span>
          <h2>{report.headline}</h2>
          <p className="muted small">
            {t.counts(problems, attention.length - problems, good.length)} · {t.checked(ago(report.checkedAtMs))}
          </p>
        </div>
        <button className="btn" onClick={onRecheck} disabled={loading}>
          {loading ? t.rechecking : t.recheck}
        </button>
      </motion.div>

      {anticipate.length > 0 && (
        <motion.div className="health-anticipate" initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ delay: 0.1 }}>
          <div className="health-anticipate-head">
            <CalendarIcon />
            <div>
              <strong>{t.anticipate}</strong>
              <small>{t.anticipateHint}</small>
            </div>
          </div>
          <ul>
            {anticipate.map((c) => (
              <li key={c.id}>
                <button onClick={() => c.group && onOpen(c.group)}>
                  <span className="dot" style={{ background: TONE[c.status] }} />
                  <strong>{c.title}</strong> — {c.summary}
                </button>
              </li>
            ))}
          </ul>
        </motion.div>
      )}

      {attention.length > 0 && (
        <div className="health-grid">
          <AnimatePresence initial={false}>
            {attention.map((c, i) => (
              <HealthCard key={c.id} check={c} index={i} onOpen={onOpen} />
            ))}
          </AnimatePresence>
        </div>
      )}

      {good.length > 0 && (
        <div className="health-good">
          <h3>{t.inOrder}</h3>
          <div className="health-tiles">
            {good.map((c, i) => {
              const Icon = ICONS[c.area];
              return (
                <motion.button
                  key={c.id}
                  layout="position"
                  className="health-tile"
                  title={c.summary}
                  onClick={() => c.group && onOpen(c.group)}
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ delay: 0.15 + i * 0.03 }}
                >
                  <span className="tile-icon"><Icon /></span>
                  <span className="tile-text">
                    <span className="ellipsis">{c.title}</span>
                    {c.figure && <small className="ellipsis">{c.figure}</small>}
                  </span>
                  <span className="tile-ok" aria-hidden>✓</span>
                </motion.button>
              );
            })}
          </div>
        </div>
      )}

      {report.needsAdmin.length > 0 && <p className="muted small health-admin">{t.needsAdmin(report.needsAdmin.join(", "))}</p>}
    </section>
  );
}

function HealthCard({ check: c, index, onOpen }: { check: Check; index: number; onOpen: (group: string) => void }) {
  const t = useT().system.health;
  const Icon = ICONS[c.area];
  return (
    <motion.article
      layout="position"
      className={`card health-card status-${c.status}`}
      style={{ "--tone": TONE[c.status] } as React.CSSProperties}
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.97 }}
      transition={{ delay: 0.05 + index * 0.05, duration: 0.25 }}
    >
      <div className="hc-top">
        <span className="hc-icon"><Icon /></span>
        <h3>{c.title}</h3>
        <span className="status-chip">
          <span aria-hidden>{c.status === "problem" ? "▲" : "●"}</span> {t.status[c.status]}
        </span>
      </div>
      {c.figure && <div className="hc-figure">{c.figure}</div>}
      {c.gauge !== null && (
        <div className="hc-bar" aria-hidden>
          <span style={barFill(c.gauge)} />
        </div>
      )}
      <p className="hc-summary">{c.summary}</p>
      {c.advice && <p className="hc-advice">{c.advice}</p>}
      <div className="hc-foot">
        {c.anticipate && (
          <span className="hc-flag">
            <CalendarIcon width={13} height={13} /> {t.anticipate}
          </span>
        )}
        {c.group && (
          <button className="link" onClick={() => onOpen(c.group!)}>
            {t.seeDetails} →
          </button>
        )}
      </div>
    </motion.article>
  );
}
