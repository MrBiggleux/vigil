import { motion } from "motion/react";
import { useActivity } from "../lib/activity";
import { agoLabel } from "../views/Activity";
import { useT } from "../i18n";

/** "While you were away…" — a summary of unread events on the overview. */
export function AwayBanner({ onOpen }: { onOpen: () => void }) {
  const t = useT().overview.away;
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
          {t.happened(unread)}
          {problems > 0 && t.problems(problems)}
        </strong>
        {latest && <span className="muted">{t.latest(latest.title, agoLabel(latest.atMs))}</span>}
      </span>
      <span className="link">{t.see}</span>
    </motion.button>
  );
}
