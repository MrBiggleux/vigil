import { AnimatePresence, motion } from "motion/react";
import { useMoved } from "../hooks/useMoved";
import { WeeklyTeaser } from "./Weekly";
import { Gauge } from "../components/Gauge";
import { HealthHero } from "../components/HealthHero";
import { AwayBanner } from "../components/AwayBanner";
import { InfoTip } from "../components/InfoTip";
import { InsightCard } from "../components/InsightCard";
import { Sparkline } from "../components/Sparkline";
import type { View } from "../components/Sidebar";
import type { HistoryPoint } from "../hooks/useReport";
import { barFill, bytes, pct, rate, ratio, tone } from "../lib/format";
import type { AppGroup, Insight, Report } from "../lib/types";
import type { RequestAi } from "../App";
import { SparkleIcon } from "../components/Icons";
import { useT } from "../i18n";

interface Props {
  report: Report;
  history: HistoryPoint[];
  onNavigate: (view: View) => void;
  onAskAi: RequestAi;
  onAskInsight: (insight: Insight) => void;
}

export function Overview({ report, history, onNavigate, onAskAi, onAskInsight }: Props) {
  const t = useT();
  const o = t.overview;
  const { cpu, memory, machine } = report;
  const memPct = ratio(memory.used, memory.total);
  const commit = memory.commit;
  const virtPct = commit ? ratio(commit.total, commit.limit) : ratio(memory.swapUsed, memory.swapTotal);
  const busyCores = cpu.perCore.filter((c) => c >= 50).length;

  const top = topConsumers(report.apps, memory.total);
  const moved = useMoved(top.map((c) => c.app.key).join("|"));
  const diskRead = report.apps.reduce((n, a) => n + a.diskRead, 0);
  const diskWrite = report.apps.reduce((n, a) => n + a.diskWrite, 0);
  const diskTop = [...report.apps].sort((a, b) => b.diskRead + b.diskWrite - (a.diskRead + a.diskWrite))[0];
  // Disk activity has no 0–100% scale: the sparkline is relative to its own peak.
  const diskPeak = Math.max(1, ...history.map((h) => h.disk));
  const net = report.network;
  const netTop = busiestOnNetwork(report.apps, net.perApp);
  const netPeak = Math.max(1, ...history.map((h) => h.net));
  const alerts = report.insights.slice(0, 3);

  return (
    <div className="view">
      <AwayBanner onOpen={() => onNavigate("activity")} />
      <WeeklyTeaser onOpen={() => onNavigate("weekly")} />
      <div className="hero-row">
        <HealthHero report={report} />
        <button className="btn ai-cta" onClick={() => onAskAi({})}>
          <SparkleIcon width={16} height={16} /> {o.analyzeWithAi}
        </button>
      </div>

      <div className="metric-grid">
        <MetricCard
          title={o.cpu.title}
          color="var(--m-cpu)"
          tip={o.cpu.tip}
          value={cpu.usage}
          big={pct(cpu.usage)}
          spark={history.map((h) => h.cpu)}
          lines={[
            busyCores === 0
              ? o.cpu.allCoresFree(machine.logicalCores)
              : o.cpu.busyCores(busyCores, machine.logicalCores),
          ]}
        />
        <MetricCard
          title={o.memory.title}
          color="var(--m-memory)"
          tip={o.memory.tip}
          value={memPct}
          busyAt={75}
          hotAt={90}
          big={pct(memPct)}
          spark={history.map((h) => h.memory)}
          lines={[o.memory.inUse(bytes(memory.used), bytes(memory.total)), o.memory.available(bytes(memory.available))]}
        />
        <MetricCard
          title={commit ? o.virtual.title : o.virtual.swapTitle}
          color="var(--m-memory)"
          dashed
          tip={commit ? o.virtual.tip : o.virtual.swapTip}
          value={virtPct}
          busyAt={75}
          hotAt={90}
          big={pct(virtPct)}
          spark={history.map((h) => h.commit ?? 0)}
          lines={
            commit
              ? [o.virtual.reserved(bytes(commit.total)), o.virtual.limit(bytes(commit.limit))]
              : [o.virtual.swapUsed(bytes(memory.swapUsed), bytes(memory.swapTotal))]
          }
        />
        <MetricCard
          title={o.disk.title}
          color="var(--m-disk)"
          tip={o.disk.tip}
          big={rate(diskRead + diskWrite)}
          spark={history.map((h) => (h.disk / diskPeak) * 100)}
          lines={[
            o.disk.readWritten(rate(diskRead), rate(diskWrite)),
            diskTop && diskTop.diskRead + diskTop.diskWrite > 0 ? o.disk.busiest(diskTop.displayName) : o.disk.quiet,
          ]}
        />
        <MetricCard
          title={o.network.title}
          color="var(--m-net)"
          tip={net.perApp ? o.network.tip : o.network.tipConnections}
          big={rate(net.received + net.sent)}
          spark={history.map((h) => (h.net / netPeak) * 100)}
          lines={[
            o.network.receivedSent(rate(net.received), rate(net.sent)),
            netTop ? (net.perApp ? o.network.busiest(netTop.displayName) : o.network.mostConnections(netTop.displayName, netTop.net.connections)) : o.network.quiet,
          ]}
        />
      </div>

      <div className="two-col">
        <section className="card">
          <header className="card-head">
            <h2>{o.consumers.title}</h2>
            <span className="mini-legend">
              <span><span className="metric-dot" style={{ background: "var(--m-memory)" }} />{o.consumers.memory}</span>
              <span><span className="metric-dot" style={{ background: "var(--m-cpu)" }} />{o.consumers.processor}</span>
            </span>
            <button className="link" onClick={() => onNavigate("apps")}>{o.consumers.allApps}</button>
          </header>
          <ul className="consumer-list">
            <AnimatePresence initial={false}>
              {top.map(({ app, memPct: m }) => (
                <motion.li key={app.key} layout={moved ? "position" : false} transition={{ type: "spring", stiffness: 400, damping: 40 }}>
                  <div className="consumer-top">
                    <span className={`cat-dot cat-${app.category}`} />
                    <strong>{app.displayName}</strong>
                    <span className="consumer-figures">
                      {bytes(app.memory)} · {pct(app.cpu)} {o.consumers.cpu}
                    </span>
                  </div>
                  <div className="dual-bar">
                    <span className="bar-mem" style={barFill(m * 2, 1)} />
                    <span className="bar-cpu" style={barFill(app.cpu * 2, 1)} />
                  </div>
                  <p className="consumer-summary">{app.summary}</p>
                </motion.li>
              ))}
            </AnimatePresence>
          </ul>
        </section>

        <section className="card">
          <header className="card-head">
            <h2>{o.noticed.title}</h2>
            <button className="link" onClick={() => onNavigate("insights")}>{o.noticed.allInsights}</button>
          </header>
          <div className="insight-stack">
            <AnimatePresence initial={false} mode="popLayout">
              {alerts.length === 0 ? (
                <motion.p key="none" className="empty" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
                  {o.noticed.none}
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

function MetricCard({ title, tip, color, dashed, value, big, spark, lines, busyAt, hotAt }: MetricCardProps) {
  const status = useT().overview.status;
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
        {state !== "calm" && (
          <span className={`status-chip tone-${state}`}>
            <span aria-hidden>{state === "hot" ? "▲" : "●"}</span> {status[state]}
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

/**
 * The app using the network most: by traffic when it is measured per app,
 * otherwise by open connections. None when nothing moves.
 */
function busiestOnNetwork(apps: AppGroup[], perApp: boolean): AppGroup | undefined {
  const score = (a: AppGroup) => (perApp ? a.net.received + a.net.sent : a.net.connections);
  const top = apps.reduce<AppGroup | undefined>((best, a) => (!best || score(a) > score(best) ? a : best), undefined);
  // Under 1 KB/s is background chatter, not "using the network".
  return top && score(top) > (perApp ? 1024 : 0) ? top : undefined;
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
