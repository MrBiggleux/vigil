import { AnimatePresence, motion } from "motion/react";
import { Gauge } from "../components/Gauge";
import { HealthHero } from "../components/HealthHero";
import { AwayBanner } from "../components/AwayBanner";
import { InfoTip } from "../components/InfoTip";
import { InsightCard } from "../components/InsightCard";
import { Sparkline } from "../components/Sparkline";
import type { View } from "../components/Sidebar";
import type { HistoryPoint } from "../hooks/useReport";
import { bytes, pct, rate, ratio, tone } from "../lib/format";
import type { AppGroup, Insight, Report } from "../lib/types";
import type { RequestAi } from "../App";
import { SparkleIcon } from "../components/Icons";

interface Props {
  report: Report;
  history: HistoryPoint[];
  onNavigate: (view: View) => void;
  onAskAi: RequestAi;
  onAskInsight: (insight: Insight) => void;
}

export function Overview({ report, history, onNavigate, onAskAi, onAskInsight }: Props) {
  const { cpu, memory, machine } = report;
  const memPct = ratio(memory.used, memory.total);
  const commit = memory.commit;
  const virtPct = commit ? ratio(commit.total, commit.limit) : ratio(memory.swapUsed, memory.swapTotal);
  const busyCores = cpu.perCore.filter((c) => c >= 50).length;

  const top = topConsumers(report.apps, memory.total);
  const diskRead = report.apps.reduce((n, a) => n + a.diskRead, 0);
  const diskWrite = report.apps.reduce((n, a) => n + a.diskWrite, 0);
  const diskTop = [...report.apps].sort((a, b) => b.diskRead + b.diskWrite - (a.diskRead + a.diskWrite))[0];
  // Disk activity has no 0–100% scale: the sparkline is relative to its own peak.
  const diskPeak = Math.max(1, ...history.map((h) => h.disk));
  const alerts = report.insights.slice(0, 3);

  return (
    <div className="view">
      <AwayBanner onOpen={() => onNavigate("activity")} />
      <div className="hero-row">
        <HealthHero report={report} />
        <button className="btn ai-cta" onClick={() => onAskAi({})}>
          <SparkleIcon width={16} height={16} /> Analyze with AI
        </button>
      </div>

      <div className="metric-grid">
        <MetricCard
          title="Processor"
          color="var(--m-cpu)"
          tip="How hard the processor is working right now. Sustained values above 80% make everything feel slow."
          value={cpu.usage}
          big={pct(cpu.usage)}
          spark={history.map((h) => h.cpu)}
          lines={[
            busyCores === 0
              ? `All ${machine.logicalCores} cores have spare capacity.`
              : `${busyCores} of ${machine.logicalCores} cores are more than half busy.`,
          ]}
        />
        <MetricCard
          title="Physical memory"
          color="var(--m-memory)"
          tip="RAM: the fast memory apps use for what they are working on. Above ~85%, Windows starts pushing data to the disk."
          value={memPct}
          busyAt={75}
          hotAt={90}
          big={pct(memPct)}
          spark={history.map((h) => h.memory)}
          lines={[`${bytes(memory.used)} of ${bytes(memory.total)} in use`, `${bytes(memory.available)} available`]}
        />
        <MetricCard
          title={commit ? "Virtual memory" : "Swap"}
          color="var(--m-memory)"
          dashed
          tip={
            commit
              ? "Memory apps have reserved (RAM + page file). If it reaches the limit, apps crash or refuse to open."
              : "Memory pushed out to disk because RAM was short."
          }
          value={virtPct}
          busyAt={75}
          hotAt={90}
          big={pct(virtPct)}
          spark={history.map((h) => h.commit ?? 0)}
          lines={
            commit
              ? [`${bytes(commit.total)} reserved`, `limit ${bytes(commit.limit)}`]
              : [`${bytes(memory.swapUsed)} of ${bytes(memory.swapTotal)} used`]
          }
        />
        <MetricCard
          title="Disk activity"
          color="var(--m-disk)"
          tip="Data apps read from and write to your drives each second. Long bursts make apps slow to open and save."
          big={rate(diskRead + diskWrite)}
          spark={history.map((h) => (h.disk / diskPeak) * 100)}
          lines={[
            `${rate(diskRead)} read · ${rate(diskWrite)} written`,
            diskTop && diskTop.diskRead + diskTop.diskWrite > 0 ? `Busiest: ${diskTop.displayName}` : "Nothing is using the disk much.",
          ]}
        />
      </div>

      <div className="two-col">
        <section className="card">
          <header className="card-head">
            <h2>Who is using what</h2>
            <span className="mini-legend">
              <span><span className="metric-dot" style={{ background: "var(--m-memory)" }} />Memory</span>
              <span><span className="metric-dot" style={{ background: "var(--m-cpu)" }} />Processor</span>
            </span>
            <button className="link" onClick={() => onNavigate("apps")}>All apps →</button>
          </header>
          <ul className="consumer-list">
            <AnimatePresence initial={false}>
              {top.map(({ app, memPct: m }) => (
                <motion.li key={app.key} layout transition={{ type: "spring", stiffness: 400, damping: 40 }}>
                  <div className="consumer-top">
                    <span className={`cat-dot cat-${app.category}`} />
                    <strong>{app.displayName}</strong>
                    <span className="consumer-figures">
                      {bytes(app.memory)} · {pct(app.cpu)} CPU
                    </span>
                  </div>
                  <div className="dual-bar">
                    <span className="bar-mem" style={{ width: `${Math.min(100, m * 2)}%` }} />
                    <span className="bar-cpu" style={{ width: `${Math.min(100, app.cpu * 2)}%` }} />
                  </div>
                  <p className="consumer-summary">{app.summary}</p>
                </motion.li>
              ))}
            </AnimatePresence>
          </ul>
        </section>

        <section className="card">
          <header className="card-head">
            <h2>What Vigil noticed</h2>
            <button className="link" onClick={() => onNavigate("insights")}>All insights →</button>
          </header>
          <div className="insight-stack">
            <AnimatePresence initial={false} mode="popLayout">
              {alerts.length === 0 ? (
                <motion.p key="none" className="empty" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
                  Nothing worth worrying about right now.
                </motion.p>
              ) : (
                alerts.map((i) => <InsightCard key={i.id} insight={i} compact onAsk={onAskInsight} />)
              )}
            </AnimatePresence>
          </div>
        </section>
      </div>
    </div>
  );
}

interface MetricCardProps {
  title: string;
  tip: string;
  /** Identity colour of the measure (same everywhere in Vigil). */
  color: string;
  /** Virtual memory: memory's colour, told apart by dashes. */
  dashed?: boolean;
  /** 0–100; without it the card shows the figure alone (no gauge, no status). */
  value?: number;
  big: string;
  spark: number[];
  lines: string[];
  busyAt?: number;
  hotAt?: number;
}

const STATUS: Record<string, string> = { busy: "Busy", hot: "Very high" };

function MetricCard({ title, tip, color, dashed, value, big, spark, lines, busyAt, hotAt }: MetricCardProps) {
  const state = value === undefined ? "calm" : tone(value, busyAt, hotAt);
  return (
    // React tip: a CSS variable set in `style` flows to every child, so the gauge
    // and the sparkline pick the measure's colour without extra props.
    <section className={`card metric tone-${state} ${dashed ? "dashed" : ""}`} style={{ "--metric": color } as React.CSSProperties}>
      <header className="card-head">
        <h2>
          <span className={`metric-dot ${dashed ? "hollow" : ""}`} />
          {title} <InfoTip text={tip} />
        </h2>
        {STATUS[state] && (
          <span className={`status-chip tone-${state}`}>
            <span aria-hidden>{state === "hot" ? "▲" : "●"}</span> {STATUS[state]}
          </span>
        )}
      </header>
      <div className="metric-body">
        {value !== undefined ? (
          <Gauge value={value} busyAt={busyAt} hotAt={hotAt}>
            <span className="gauge-value-text">{big}</span>
          </Gauge>
        ) : (
          <div className="metric-figure">{big}</div>
        )}
        <div className="metric-lines">
          {lines.map((l) => (
            <p key={l}>{l}</p>
          ))}
        </div>
      </div>
      <Sparkline values={spark} className="metric-spark" />
    </section>
  );
}

/** Ranks apps by a blend of memory share and processor use. */
function topConsumers(apps: AppGroup[], totalMemory: number) {
  return apps
    .map((app) => {
      const memPct = ratio(app.memory, totalMemory);
      return { app, memPct, score: memPct + app.cpu * 1.5 };
    })
    .sort((a, b) => b.score - a.score)
    .slice(0, 5);
}
