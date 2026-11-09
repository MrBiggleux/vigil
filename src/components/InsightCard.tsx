import { motion } from "motion/react";
import { memo } from "react";
import type { Insight } from "../lib/types";
import { BulbIcon, SparkleIcon } from "./Icons";
import { useT } from "../i18n";

interface Props {
  insight: Insight;
  compact?: boolean;
  onAsk?: (insight: Insight) => void;
}

/**
 * React tip: memo skips the render when the props compare equal. The report
 * rebuilds every insight object each second; comparing what is shown keeps the
 * card (and Motion's layout measurement) still while its text doesn't change.
 */
export const InsightCard = memo(InsightCardView, (a, b) => {
  const x = a.insight;
  const y = b.insight;
  return (
    a.compact === b.compact &&
    a.onAsk === b.onAsk &&
    x.id === y.id &&
    x.severity === y.severity &&
    x.title === y.title &&
    x.detail === y.detail &&
    x.suggestion === y.suggestion
  );
});

function InsightCardView({ insight, compact = false, onAsk }: Props) {
  const t = useT().overview.insightCard;
  return (
    <motion.article
      layout
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.98 }}
      transition={{ duration: 0.25 }}
      className={`insight sev-${insight.severity}`}
    >
      <div className="insight-head">
        <span className="sev-pill">{t.severity[insight.severity]}</span>
        <h3>{insight.title}</h3>
        {onAsk && (
          <button className="ask-ai" onClick={() => onAsk(insight)} title={t.askTitle}>
            <SparkleIcon width={13} height={13} /> {t.ask}
          </button>
        )}
      </div>
      {!compact && <p className="insight-detail">{insight.detail}</p>}
      {insight.suggestion && (
        <p className="insight-suggestion">
          <BulbIcon />
          <span>{insight.suggestion}</span>
        </p>
      )}
    </motion.article>
  );
}
