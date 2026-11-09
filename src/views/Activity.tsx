import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import { activity, useActivity, type ActivityEvent, type EventLevel, type NotifySettings } from "../lib/activity";

type Filter = "all" | "alerts" | "resolved" | "updates" | "actions";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "all", label: "Everything" },
  { id: "alerts", label: "Problems" },
  { id: "resolved", label: "Back to normal" },
  { id: "updates", label: "Installed apps" },
  { id: "actions", label: "Your actions & AI" },
];

const SOFTWARE_ACTION = /^(Updated |Couldn't update |Finished (updating|installing) |Opened (the|a downloaded) installer)/;

export function Activity() {
  const { events, unread } = useActivity();
  const [filter, setFilter] = useState<Filter>("all");
  // Remember which events were new when the view opened, then mark them read.
  const [freshIds] = useState(() => new Set(activity.get().events.filter((e) => !e.read).map((e) => e.id)));

  useEffect(() => {
    const t = window.setTimeout(() => activity.markAllRead(), 1200);
    return () => window.clearTimeout(t);
  }, [unread]);

  const shown = useMemo(() => {
    const list = [...events].reverse().filter((e) => {
      if (filter === "alerts") return e.kind === "problem";
      if (filter === "resolved") return e.kind === "resolved" || e.kind === "status";
      // New versions; updates, installs and uninstalls made elsewhere; the ones you ran from Vigil.
      if (filter === "updates") return e.kind === "updates" || (e.kind === "action" && SOFTWARE_ACTION.test(e.title));
      if (filter === "actions") return e.kind === "action" || e.kind === "ai";
      return true;
    });
    const days = new Map<string, ActivityEvent[]>();
    for (const e of list) {
      const key = dayLabel(e.atMs);
      days.set(key, [...(days.get(key) ?? []), e]);
    }
    return [...days.entries()];
  }, [events, filter]);

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Activity</h1>
          <p className="muted">
            What happened on your PC — problems, when they went away, and what you did about them. Vigil keeps
            watching from the tray, so nothing is missed while you are away.
          </p>
        </div>
        <button className="btn ghost" onClick={() => activity.clear()} disabled={events.length === 0}>Clear history</button>
      </header>

      <div className="activity-layout">
        <section className="card">
          <div className="chips left">
            {FILTERS.map((f) => (
              <button key={f.id} className={`chip ${filter === f.id ? "selected" : ""}`} onClick={() => setFilter(f.id)}>
                {f.label}
              </button>
            ))}
          </div>

          {shown.length === 0 && (
            <div className="empty-state">
              <h2>Nothing to report</h2>
              <p className="muted">Vigil records an event when something lasts long enough to matter.</p>
            </div>
          )}

          {shown.map(([day, list]) => (
            <div key={day} className="day">
              <div className="day-label">{day}</div>
              <ol className="timeline">
                <AnimatePresence initial={false}>
                  {list.map((e) => (
                    <motion.li
                      key={e.id}
                      layout
                      initial={{ opacity: 0, x: -8 }}
                      animate={{ opacity: 1, x: 0 }}
                      className={`tl-item lvl-${e.level} ${freshIds.has(e.id) ? "fresh" : ""}`}
                    >
                      <span className="tl-dot">{icon(e)}</span>
                      <div className="tl-body">
                        <div className="tl-top">
                          <strong>{e.title}</strong>
                          <time>{timeLabel(e.atMs)}</time>
                        </div>
                        {e.body.split("\n\n").map((para, i) => (
                          <p key={i} className={i === 0 ? "muted" : "tl-tip"}>{para}</p>
                        ))}
                      </div>
                    </motion.li>
                  ))}
                </AnimatePresence>
              </ol>
            </div>
          ))}
        </section>

        <NotificationSettings />
      </div>
    </div>
  );
}

function NotificationSettings() {
  const [s, setS] = useState<NotifySettings | null>(null);
  useEffect(() => {
    activity.settings().then(setS);
  }, []);
  if (!s) return <section className="card" />;

  const update = (patch: Partial<NotifySettings>) => {
    const next = { ...s, ...patch };
    setS(next);
    activity.saveSettings(next);
  };
  const levels: { id: EventLevel; label: string }[] = [
    { id: "critical", label: "Only serious problems" },
    { id: "warning", label: "Problems" },
    { id: "info", label: "Everything" },
  ];

  return (
    <section className="card notify-settings">
      <h2>Notifications</h2>
      <label className="toggle">
        <input type="checkbox" checked={s.system} onChange={(e) => update({ system: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>Windows notifications</strong>
          <small>Pop up in the corner of the screen and stay in the notification centre.</small>
        </div>
      </label>
      <div className={`notify-group ${s.system ? "" : "disabled"}`}>
        <span className="footer-label">Notify me about</span>
        <div className="segmented small">
          {levels.map((l) => (
            <button key={l.id} className={s.minLevel === l.id ? "on" : ""} onClick={() => update({ minLevel: l.id })} disabled={!s.system}>
              {l.label}
            </button>
          ))}
        </div>
        <label className="toggle">
          <input type="checkbox" checked={s.resolved} onChange={(e) => update({ resolved: e.target.checked })} disabled={!s.system} />
          <span className="toggle-track" />
          <div>
            <strong>When things go back to normal</strong>
            <small>So you know you can stop worrying.</small>
          </div>
        </label>
        <label className="toggle">
          <input type="checkbox" checked={s.onlyInBackground} onChange={(e) => update({ onlyInBackground: e.target.checked })} disabled={!s.system} />
          <span className="toggle-track" />
          <div>
            <strong>Only when Vigil is in the background</strong>
            <small>While you are looking at Vigil, alerts appear inside the app instead.</small>
          </div>
        </label>
        <button className="btn" onClick={() => activity.test()} disabled={!s.system}>Send a test notification</button>
      </div>
      <p className="muted small">
        Vigil waits until a problem lasts at least 10 seconds before telling you, and won't repeat the same alert within
        15 minutes.
      </p>
    </section>
  );
}

function icon(e: ActivityEvent) {
  if (e.kind === "resolved" || e.kind === "status") return "✓";
  if (e.kind === "action") return "↳";
  if (e.kind === "ai") return "✦";
  if (e.kind === "updates") return "↑";
  return e.level === "critical" ? "!" : "•";
}

function dayLabel(ms: number) {
  const d = new Date(ms);
  const today = new Date();
  const yesterday = new Date(Date.now() - 86_400_000);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === yesterday.toDateString()) return "Yesterday";
  return d.toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
}

export function timeLabel(ms: number) {
  return new Date(ms).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
}

export function agoLabel(ms: number) {
  const m = Math.round((Date.now() - ms) / 60_000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  return h < 24 ? `${h} h ago` : `${Math.round(h / 24)} d ago`;
}
