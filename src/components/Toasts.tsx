import { AnimatePresence, motion } from "motion/react";
import { useEffect } from "react";
import { activity, useActivity, type ActivityEvent } from "../lib/activity";
import { useT } from "../i18n";

/** In-app notifications, bottom-right. Click one to open Activity. */
export function Toasts({ onOpen, suppressed }: { onOpen: () => void; suppressed: boolean }) {
  const { toasts } = useActivity();
  return (
    <div className="toasts">
      <AnimatePresence>
        {!suppressed &&
          toasts.map((t) => <Toast key={t.id} event={t} onOpen={onOpen} />)}
      </AnimatePresence>
    </div>
  );
}

function Toast({ event, onOpen }: { event: ActivityEvent; onOpen: () => void }) {
  const dismiss = useT().overview.toast.dismiss;
  useEffect(() => {
    const t = window.setTimeout(() => activity.dismissToast(event.id), event.level === "critical" ? 12000 : 7000);
    return () => window.clearTimeout(t);
  }, [event.id, event.level]);
  return (
    <motion.div
      layout
      className={`toast lvl-${event.level}`}
      initial={{ opacity: 0, y: 16, scale: 0.97 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, x: 40 }}
      transition={{ type: "spring", stiffness: 420, damping: 34 }}
      onClick={() => {
        activity.dismissToast(event.id);
        onOpen();
      }}
    >
      <span className="toast-bar" />
      <div className="toast-body">
        <strong>{event.title}</strong>
        <p>{event.body.split("\n\n")[0]}</p>
      </div>
      <button
        className="toast-close"
        onClick={(e) => {
          e.stopPropagation();
          activity.dismissToast(event.id);
        }}
        aria-label={dismiss}
      >
        ✕
      </button>
    </motion.div>
  );
}
