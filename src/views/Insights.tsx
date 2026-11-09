import { AnimatePresence } from "motion/react";
import { InsightCard } from "../components/InsightCard";
import type { Insight, Report } from "../lib/types";
import { useT } from "../i18n";

export function Insights({ report, onAskInsight }: { report: Report; onAskInsight: (i: Insight) => void }) {
  const t = useT().insights;
  const { insights } = report;
  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{t.title}</h1>
          <p className="muted">{t.intro}</p>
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
            <h2>{t.allQuiet}</h2>
            <p className="muted">{t.allQuietText}</p>
          </div>
        )}
      </div>
    </div>
  );
}
