import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import type { RequestAi } from "../App";
import { SparkleIcon } from "../components/Icons";
import { Select, type SelectOption } from "../components/Select";
import type { View } from "../components/Sidebar";
import { intlTag, useLocale, useT } from "../i18n";
import { barFill, bytes, pct } from "../lib/format";
import type { BgActivity } from "../lib/types";
import "./background.css";
import type { HealthStatus } from "../lib/health";
import {
  hoursText,
  periodLabel,
  reportMarkdown,
  setShownReport,
  weekdayName,
  weeklyApi,
  type AppWeek,
  type ReportEntry,
  type WeekStats,
  type WeeklyReport,
  type WeeklySettings,
} from "../lib/weekly";
import "./weekly.css";

const TONE: Record<HealthStatus, string> = { good: "var(--calm)", watch: "var(--busy)", problem: "var(--hot)" };

interface Props {
  onNavigate: (view: View) => void;
  onAskAi: RequestAi;
  /** Open this report (from an Activity event); otherwise the latest. */
  openId?: string | null;
}

/**
 * The weekly report. A page of its own (not a dialog): past weeks can be
 * browsed, and each recommendation leads to the view that helps.
 */
export function Weekly({ onNavigate, onAskAi, openId }: Props) {
  const t = useT();
  const w = t.weekly;
  const locale = useLocale();
  const [list, setList] = useState<ReportEntry[] | null>(null);
  const [picked, setPicked] = useState<string | null>(openId ?? null);
  const [report, setReport] = useState<WeeklyReport | null>(null);
  const [settings, setSettings] = useState<WeeklySettings | null>(null);
  const [making, setMaking] = useState(false);
  const [copied, setCopied] = useState(false);

  // An entry is "id" or "id|manual": two reports can share a date.
  const keyOf = (e: { id: string; manual: boolean }) => `${e.id}${e.manual ? "|m" : ""}`;

  useEffect(() => {
    weeklyApi.list().then(setList);
    weeklyApi.settings().then(setSettings);
    return weeklyApi.onReport((r) => {
      weeklyApi.list().then(setList);
      setPicked(keyOf(r));
    });
  }, []);
  useEffect(() => {
    if (openId) setPicked(openId);
  }, [openId]);

  // Reloaded when the language changes: the Rust side rewords the report.
  useEffect(() => {
    if (!list) return;
    const key = picked ?? (list[0] ? keyOf(list[0]) : null);
    if (!key) {
      setReport(null);
      return;
    }
    const [id, m] = key.split("|");
    weeklyApi.get(id, m === "m").then((r) => {
      setReport(r);
      setShownReport(r);
    });
  }, [list, picked, locale]);

  const make = async () => {
    setMaking(true);
    try {
      const r = await weeklyApi.generate();
      setList(await weeklyApi.list());
      setPicked(keyOf(r));
      setReport(r);
      setShownReport(r);
    } finally {
      setMaking(false);
    }
  };

  const copy = async () => {
    if (!report) return;
    await navigator.clipboard.writeText(reportMarkdown(report, t));
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  const options: SelectOption<string>[] = (list ?? []).map((e) => ({
    value: keyOf(e),
    label: periodLabel(e),
    hint: e.manual ? w.manual : undefined,
  }));

  return (
    <div className="view weekly-view">
      <header className="view-head">
        <div>
          <h1>{w.title}</h1>
          <p className="muted">{w.subtitle}</p>
        </div>
        <div className="head-actions">
          {options.length > 0 && report && <Select label={w.week} value={keyOf(report)} options={options} onChange={setPicked} />}
          <button className="btn" onClick={make} disabled={making} title={w.generateHint}>
            {making ? w.generating : w.generate}
          </button>
          {report && (
            <>
              <button className="btn" onClick={copy} title={w.copyHint}>{copied ? w.copied : w.copy}</button>
              <button className="btn ai-cta" onClick={() => onAskAi({})}>
                <SparkleIcon width={15} height={15} /> {t.common.askAi}
              </button>
            </>
          )}
        </div>
      </header>

      {list === null ? (
        <p className="muted">{w.loading}</p>
      ) : !report ? (
        <section className="card wk-empty">
          <h2>{w.empty.title}</h2>
          <p className="muted">{settings && !settings.enabled ? w.empty.off : w.empty.text(weekdayName(settings?.day ?? 0))}</p>
          <button className="btn primary" onClick={make} disabled={making}>{making ? w.generating : w.generate}</button>
        </section>
      ) : (
        <AnimatePresence mode="wait">
          <motion.div
            key={keyOf(report)}
            className="wk-body"
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            transition={{ duration: 0.18 }}
          >
            <Report report={report} onNavigate={onNavigate} />
          </motion.div>
        </AnimatePresence>
      )}
    </div>
  );
}

function Report({ report: r, onNavigate }: { report: WeeklyReport; onNavigate: (v: View) => void }) {
  const t = useT();
  const w = t.weekly;
  return (
    <>
      <section className="card wk-hero" style={{ "--tone": TONE[r.verdict] } as React.CSSProperties}>
        <div className="wk-orb" aria-hidden>
          <span />
        </div>
        <div className="wk-hero-text">
          <div className="wk-hero-top">
            <span className="wk-period">{periodLabel(r)}{r.manual ? ` · ${w.manual}` : ""}</span>
            <span className="status-chip" style={{ "--tone": TONE[r.verdict] } as React.CSSProperties}>
              <span>●</span> {w.verdict[r.verdict]}
            </span>
          </div>
          <h2>{r.headline}</h2>
          <p>
            {r.subline}
            {r.comparison && <strong className="wk-compare"> {r.comparison}</strong>}
          </p>
          {r.thin && <p className="wk-thin">{w.thin}</p>}
        </div>
      </section>

      <Figures stats={r.stats} previous={r.previous} />

      <div className="wk-grid">
        <div className="wk-col">
          <DayByDay report={r} />
          <section className="card">
            <header className="card-head">
              <h2>{w.worst.title}</h2>
            </header>
            {r.worst ? (
              <div className="wk-worst">
                <strong>{w.worst.strain[r.worst.strain]}</strong>
                <p className="muted">
                  {new Date(r.worst.from).toLocaleString(intlTag(), { weekday: "long", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}
                  {" · "}
                  {w.worst.peak(hoursText(r.worst.to - r.worst.from), pct(r.worst.peak))}
                </p>
                {r.worst.culprits.length > 0 && <p>{w.worst.with(r.worst.culprits.join(", "))}</p>}
                <button className="link" onClick={() => onNavigate("timeline")}>{w.worst.open} →</button>
              </div>
            ) : (
              <p className="muted">{w.culprits.none}</p>
            )}
            {r.culprits.length > 0 && (
              <>
                <h3 className="wk-sub">{w.culprits.title}</h3>
                <ul className="wk-list">
                  {r.culprits.map((c) => (
                    <li key={c.key}>
                      <span>{c.name}</span>
                      <span className="muted">{w.culprits.line(c.slowdowns, hoursText(c.slowdownMs))}</span>
                    </li>
                  ))}
                </ul>
              </>
            )}
          </section>
          {r.background?.length > 0 && (
            <section className="card">
              <header className="card-head">
                <h2>{t.background.weekly.title}</h2>
              </header>
              {r.backgroundText && <p className="wk-bg-text">{r.backgroundText}</p>}
              <p className="muted small">{t.background.weekly.hint}</p>
              <ul className="bg-week">
                {r.background.map((b) => (
                  <li key={b.activity}>
                    <div className="bg-week-top">
                      <span>{t.background.activities[b.activity as BgActivity]?.name ?? b.name}</span>
                      <span>{t.background.weekly.row(b.episodes, hoursText(b.ms))}</span>
                    </div>
                    <small>{t.background.activities[b.activity as BgActivity]?.explain}</small>
                  </li>
                ))}
              </ul>
              <button className="link" onClick={() => onNavigate("timeline")}>{w.worst.open} →</button>
            </section>
          )}
        </div>
        <div className="wk-col">
          <section className="card wk-todo">
            <header className="card-head">
              <h2>{w.recommendations.title}</h2>
            </header>
            {r.recommendations.length === 0 ? (
              <p className="muted">{w.recommendations.none}</p>
            ) : (
              <ol className="wk-recs">
                {r.recommendations.map((rec, i) => (
                  <motion.li key={i} initial={{ opacity: 0, x: -6 }} animate={{ opacity: 1, x: 0 }} transition={{ delay: 0.04 * i }}>
                    <span className="wk-rec-n">{i + 1}</span>
                    <div>
                      <strong>{rec.title}</strong>
                      <p>{rec.detail}</p>
                      <button className="link" onClick={() => onNavigate(rec.target as View)}>
                        {w.recommendations.go[rec.target] ?? rec.target} →
                      </button>
                    </div>
                  </motion.li>
                ))}
              </ol>
            )}
          </section>
          <TopApps report={r} />
        </div>
      </div>

      <div className="wk-grid three">
        <section className="card">
          <header className="card-head">
            <h2>{w.health.title}</h2>
            <button className="link" onClick={() => onNavigate("system")}>{w.health.open} →</button>
          </header>
          {r.health.length === 0 ? (
            <p className="muted">{w.health.none}</p>
          ) : (
            <ul className="wk-points">
              {r.health.map((h) => (
                <li key={h.id} style={{ "--tone": TONE[h.status] } as React.CSSProperties}>
                  <div className="wk-point-top">
                    <strong>{h.title}</strong>
                    <span className="status-chip"><span>●</span> {h.anticipate ? w.health.anticipate : w.health.status[h.status]}</span>
                  </div>
                  <p className="muted">{h.summary}</p>
                </li>
              ))}
            </ul>
          )}
          {r.leaks.length > 0 && (
            <>
              <h3 className="wk-sub">{w.leaks.title}</h3>
              <ul className="wk-list">
                {r.leaks.map((l) => (
                  <li key={l.key} className="stack">
                    <span>{l.name}</span>
                    <span className="muted">{w.leaks.line(new Date(l.atMs).toLocaleDateString(intlTag(), { weekday: "long" }))}</span>
                  </li>
                ))}
              </ul>
            </>
          )}
        </section>

        <section className="card">
          <header className="card-head">
            <h2>{w.updates.title}</h2>
            <button className="link" onClick={() => onNavigate("updates")}>{w.updates.open} →</button>
          </header>
          {r.updates.length === 0 ? (
            <p className="muted">{w.updates.none}</p>
          ) : (
            <ul className="wk-list">
              {r.updates.slice(0, 6).map((u) => (
                <li key={u.name}>
                  <span className="ellipsis">{u.name}</span>
                  {u.important ? <span className="wk-badge">{w.updates.important}</span> : <span className="muted mono small">{u.to}</span>}
                </li>
              ))}
              {r.updates.length > 6 && <li className="muted">{w.updates.more(r.updates.length - 6)}</li>}
            </ul>
          )}
        </section>

        <section className="card">
          <header className="card-head">
            <h2>{r.drive ? w.drive.title(r.drive.mount.replace(/[\\/]+$/, "") || r.drive.mount) : w.drive.title("—")}</h2>
            <button className="link" onClick={() => onNavigate("storage")}>{w.drive.open} →</button>
          </header>
          {r.drive && (
            <div className="wk-drive">
              <div className="wk-drive-bar">
                <span style={barFill(r.drive.total ? (1 - r.drive.free / r.drive.total) * 100 : 0)} />
              </div>
              <p>{w.drive.free(bytes(r.drive.free), pct(r.drive.total ? (r.drive.free / r.drive.total) * 100 : 0))}</p>
              {r.drive.change !== null && Math.abs(r.drive.change) >= 256 * 1024 ** 2 && (
                <p className="muted">{r.drive.change < 0 ? w.drive.less(bytes(-r.drive.change)) : w.drive.more(bytes(r.drive.change))}</p>
              )}
            </div>
          )}
        </section>
      </div>
    </>
  );
}

/** A figure, with how it moved since last week (lower is better for most). */
function Figures({ stats: s, previous: p }: { stats: WeekStats; previous: WeekStats | null }) {
  const w = useT().weekly;
  const items: { label: string; value: string; now: number | null; before: number | null; lowerIsBetter: boolean; unit: (v: number) => string }[] = [
    { label: w.figures.measured, value: hoursText(s.measuredMs), now: null, before: null, lowerIsBetter: false, unit: hoursText },
    { label: w.figures.slowdowns, value: String(s.slowdowns), now: s.slowdowns, before: p?.slowdowns ?? null, lowerIsBetter: true, unit: (v) => String(v) },
    { label: w.figures.slowdownTime, value: hoursText(s.slowdownMs), now: s.slowdownMs, before: p?.slowdownMs ?? null, lowerIsBetter: true, unit: hoursText },
    { label: w.figures.cpu, value: s.avgCpu === null ? "—" : pct(s.avgCpu), now: s.avgCpu, before: p?.avgCpu ?? null, lowerIsBetter: true, unit: (v) => pct(v) },
    { label: w.figures.memory, value: s.avgMemory === null ? "—" : pct(s.avgMemory), now: s.avgMemory, before: p?.avgMemory ?? null, lowerIsBetter: true, unit: (v) => pct(v) },
    { label: w.figures.network, value: bytes(s.network), now: null, before: null, lowerIsBetter: false, unit: bytes },
  ];
  return (
    <div className="wk-figures">
      {items.map((it, i) => {
        const delta = it.now !== null && it.before !== null ? it.now - it.before : null;
        // Percentages: a change under a point is noise.
        const flat = delta === null || Math.abs(delta) < (it.unit === hoursText ? 60_000 : 0.5);
        const better = delta !== null && (it.lowerIsBetter ? delta < 0 : delta > 0);
        return (
          <motion.div key={it.label} className="card wk-figure" initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.03 * i }}>
            <span className="wk-figure-label">{it.label}</span>
            <strong>{it.value}</strong>
            {delta !== null && (
              <span className={`wk-delta ${flat ? "flat" : better ? "better" : "worse"}`} title={w.figures.vsLast}>
                {flat ? w.figures.same : `${delta < 0 ? "↓" : "↑"} ${it.unit(Math.abs(delta))}`}
              </span>
            )}
          </motion.div>
        );
      })}
    </div>
  );
}

/** Seven columns: the measured part of each day, and its slowed-down part on top. */
function DayByDay({ report: r }: { report: WeeklyReport }) {
  const w = useT().weekly;
  const max = Math.max(3_600_000, ...r.days.map((d) => d.measuredMs));
  return (
    <section className="card wk-days">
      <header className="card-head">
        <h2>{w.days.title}</h2>
        <span className="mini-legend">
          <span><span className="metric-dot wk-dot-measured" />{w.days.measured}</span>
          <span><span className="metric-dot wk-dot-slow" />{w.days.slowdown}</span>
        </span>
      </header>
      <p className="muted small">{w.days.hint}</p>
      <div className="wk-bars" role="img" aria-label={w.days.title}>
        {r.days.map((d) => {
          const name = new Date(d.start).toLocaleDateString(intlTag(), { weekday: "short" });
          const long = new Date(d.start).toLocaleDateString(intlTag(), { weekday: "long", day: "numeric", month: "short" });
          return (
            <div key={d.start} className="wk-bar" title={w.days.tip(long, hoursText(d.measuredMs), hoursText(d.slowdownMs))}>
              <span className="wk-bar-value">{d.measuredMs ? hoursText(d.measuredMs) : ""}</span>
              <div className="wk-bar-track">
                {/* React tip: scaleY animates on the compositor; a changing height would lay the page out at every frame. */}
                <span className="wk-bar-measured" style={{ transform: `scaleY(${(d.measuredMs / max).toFixed(4)})` }} />
                <span className="wk-bar-slow" style={{ transform: `scaleY(${(Math.max(d.slowdownMs ? 0.03 : 0, d.slowdownMs / max)).toFixed(4)})` }} />
              </div>
              <span className="wk-bar-day">{name}</span>
              <span className={`wk-bar-note ${d.slowdowns ? "warn" : ""}`}>{d.measuredMs ? (d.slowdowns ? `${d.slowdowns}×` : "✓") : "—"}</span>
            </div>
          );
        })}
      </div>
    </section>
  );
}

type AppTab = "cpu" | "memory" | "network";

function TopApps({ report: r }: { report: WeeklyReport }) {
  const w = useT().weekly;
  const [tab, setTab] = useState<AppTab>("cpu");
  const rows: AppWeek[] = tab === "cpu" ? r.topCpu : tab === "memory" ? r.topMemory : r.topNetwork;
  const value = (a: AppWeek) => (tab === "cpu" ? a.cpu : tab === "memory" ? a.memory : a.network);
  const max = Math.max(1e-9, ...rows.map(value));
  const text = (a: AppWeek) => (tab === "cpu" ? w.apps.cpu(pct(a.cpu, 1)) : tab === "memory" ? w.apps.memory(bytes(a.memory)) : w.apps.network(bytes(a.network)));
  const color = tab === "cpu" ? "var(--m-cpu)" : tab === "memory" ? "var(--m-memory)" : "var(--m-net)";
  return (
    <section className="card">
      <header className="card-head">
        <h2>{w.apps.title}</h2>
      </header>
      <div className="segmented small wk-tabs">
        {(["cpu", "memory", "network"] as AppTab[]).map((k) => (
          <button key={k} className={tab === k ? "on" : ""} onClick={() => setTab(k)}>{w.apps.tabs[k]}</button>
        ))}
      </div>
      {rows.length === 0 ? (
        <p className="muted">{w.apps.none}</p>
      ) : (
        <ul className="wk-apps" style={{ "--bar": color } as React.CSSProperties}>
          {rows.map((a) => (
            <li key={a.key}>
              <div className="wk-app-top">
                <span className="ellipsis">{a.name}</span>
                <span className="muted small">{text(a)}</span>
              </div>
              <div className="wk-app-track">
                <span style={barFill((value(a) / max) * 100, 1)} />
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** The Overview teaser: a fresh report (less than 3 days old) waiting to be read. */
export function WeeklyTeaser({ onOpen }: { onOpen: () => void }) {
  const w = useT().weekly;
  const [report, setReport] = useState<WeeklyReport | null>(null);
  useEffect(() => {
    weeklyApi.get().then(setReport);
    return weeklyApi.onReport(setReport);
  }, []);
  if (!report || Date.now() - report.generatedAtMs > 3 * 86_400_000) return null;
  return (
    <motion.button className="wk-teaser" onClick={onOpen} initial={{ opacity: 0, y: -6 }} animate={{ opacity: 1, y: 0 }} style={{ "--tone": TONE[report.verdict] } as React.CSSProperties}>
      <span className="wk-teaser-dot" />
      <span className="wk-teaser-text">
        <strong>{w.teaser.title}</strong>
        <span className="muted">{report.headline}</span>
      </span>
      <span className="link">{w.teaser.open} →</span>
    </motion.button>
  );
}
