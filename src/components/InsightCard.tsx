import { motion } from "motion/react";
import type { Insight } from "../lib/types";
import { BulbIcon, SparkleIcon } from "./Icons";

const LABEL = { critical: "Needs attention", warning: "Worth a look", info: "Good to know" } as const;

interface Props {
  insight: Insight;
  compact?: boolean;
  onAsk?: (insight: Insight) => void;
}

export function InsightCard({ insight, compact = false, onAsk }: Props) {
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
        <span className="sev-pill">{LABEL[insight.severity]}</span>
        <h3>{insight.title}</h3>
        {onAsk && (
          <button className="ask-ai" onClick={() => onAsk(insight)} title="Ask the AI about this">
            <SparkleIcon width={13} height={13} /> Ask AI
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
