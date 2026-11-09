import { AnimatePresence } from "motion/react";
import { InsightCard } from "../components/InsightCard";
import type { Insight, Report } from "../lib/types";

export function Insights({ report, onAskInsight }: { report: Report; onAskInsight: (i: Insight) => void }) {
  const { insights } = report;
  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Insights</h1>
          <p className="muted">
            What Vigil has noticed, in plain words. Processor observations are based on the last minute, so a short
            spike will not raise an alarm.
          </p>
        </div>
      </header>
      <div className="insight-stack">
        <AnimatePresence initial={false} mode="popLayout">
          {insights.map((i) => (
            <InsightCard key={i.id} insight={i} onAsk={onAskInsight} />
          ))}
        </AnimatePresence>
        {insights.length === 0 && (
          <div className="card empty-state">
            <h2>All quiet</h2>
            <p className="muted">Nothing is using an unusual amount of resources right now.</p>
          </div>
        )}
      </div>
    </div>
  );
}
