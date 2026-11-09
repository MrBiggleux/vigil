import { motion } from "motion/react";
import { useActivity } from "../lib/activity";
import { agoLabel } from "../views/Activity";

/** "While you were away…" — a summary of unread events on the overview. */
export function AwayBanner({ onOpen }: { onOpen: () => void }) {
  const { events, unread } = useActivity();
  if (unread === 0) return null;
  const fresh = events.filter((e) => !e.read);
  const problems = fresh.filter((e) => e.kind === "problem").length;
  const latest = fresh[fresh.length - 1];
  return (
    <motion.button className="away-banner" onClick={onOpen} initial={{ opacity: 0, y: -6 }} animate={{ opacity: 1, y: 0 }}>
      <span className="away-dot">{unread}</span>
      <span className="away-text">
        <strong>
          {unread} thing{unread > 1 ? "s" : ""} happened while you were away
          {problems > 0 && ` — ${problems} problem${problems > 1 ? "s" : ""}`}
        </strong>
        {latest && <span className="muted"> Latest: {latest.title} ({agoLabel(latest.atMs)})</span>}
      </span>
      <span className="link">See activity →</span>
    </motion.button>
  );
}
