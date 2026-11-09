import { motion } from "motion/react";
import type { Insight } from "../lib/types";
import { BulbIcon } from "./Icons";

const LABEL = { critical: "Needs attention", warning: "Worth a look", info: "Good to know" } as const;

export function InsightCard({ insight, compact = false }: { insight: Insight; compact?: boolean }) {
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
