import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import { activity, useActivity, type ActivityEvent, type EventLevel, type NotifySettings } from "../lib/activity";
import { getT, intlTag, useT } from "../i18n";

type Filter = "all" | "alerts" | "resolved" | "updates" | "background" | "services" | "actions";

const FILTERS: Filter[] = ["all", "alerts", "resolved", "updates", "background", "services", "actions"];

// Older journals: software actions recorded before they carried the "updates" subject.
const LEGACY_SOFTWARE_ACTION = /^(Updated |Couldn't update |Finished (updating|installing) |Opened (the|a downloaded) installer)/;

/** Events rendered at first, then per click on "show more". */
const PAGE = 80;

export function Activity({ onOpenReport }: { onOpenReport: (id: string | null) => void }) {
  const t = useT();
  const a = t.activity;
  const { events, unread } = useActivity();
  const [filter, setFilter] = useState<Filter>("all");
  // Remember which events were new when the view opened, then mark them read.
  const [freshIds] = useState(() => new Set(activity.get().events.filter((e) => !e.read).map((e) => e.id)));

  useEffect(() => {
    const t = window.setTimeout(() => activity.markAllRead(), 1200);
    return () => window.clearTimeout(t);
  }, [unread]);

  // React tip: rendering 500 animated rows costs memory and time even when
  // nobody scrolls that far. Show the newest ones and grow the list on demand.
  const [limit, setLimit] = useState(PAGE);
  useEffect(() => setLimit(PAGE), [filter]);

  const { shown, hidden } = useMemo(() => {
    const all = [...events].reverse().filter((e) => {
      if (filter === "alerts") return e.kind === "problem";
      if (filter === "resolved") return e.kind === "resolved" || e.kind === "status" || e.kind === "report";
      // New versions; updates, installs and uninstalls made elsewhere; the ones you ran from Vigil.
      if (filter === "updates")
        return e.kind === "updates" || e.subject === "updates" || (e.kind === "action" && LEGACY_SOFTWARE_ACTION.test(e.title));
      // Background work forced on the PC (episodes, long Group Policy runs).
      if (filter === "background") return e.subject?.startsWith("bg-episode:") ?? false;
      // Started, stopped, reconfigured, deleted, uninstalled or restored from the Services view.
      if (filter === "services") return e.subject?.startsWith("service:") ?? false;
      if (filter === "actions") return e.kind === "action" || e.kind === "ai";
      return true;
    });
    const list = all.slice(0, limit);
    const days = new Map<string, ActivityEvent[]>();
    for (const e of list) {
      const key = dayLabel(e.atMs, t.common.time);
      const day = days.get(key);
      if (day) day.push(e);
      else days.set(key, [e]);
    }
    return { shown: [...days.entries()], hidden: all.length - list.length };
  }, [events, filter, t, limit]);

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{a.title}</h1>
          <p className="muted">{a.intro}</p>
        </div>
        <button className="btn ghost" onClick={() => activity.clear()} disabled={events.length === 0}>{a.clear}</button>
      </header>

      <div className="activity-layout">
        <section className="card">
          <div className="chips left">
            {FILTERS.map((f) => (
              <button key={f} className={`chip ${filter === f ? "selected" : ""}`} onClick={() => setFilter(f)}>
                {f === "background" ? t.background.activityFilter : a.filters[f]}
              </button>
            ))}
          </div>

          {shown.length === 0 && (
            <div className="empty-state">
              <h2>{a.empty}</h2>
              <p className="muted">{a.emptyText}</p>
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
                        {e.kind === "report" && (
                          <button className="link" onClick={() => onOpenReport(e.subject?.replace(/^weekly:/, "") ?? null)}>
                            {t.weekly.activityOpen} →
                          </button>
                        )}
                      </div>
                    </motion.li>
                  ))}
                </AnimatePresence>
              </ol>
            </div>
          ))}
          {hidden > 0 && (
            <button className="btn ghost show-more" onClick={() => setLimit((l) => l + PAGE)}>
              {a.showMore(Math.min(hidden, PAGE))}
            </button>
          )}
        </section>

        <NotificationSettings />
      </div>
    </div>
  );
}

function NotificationSettings() {
  const n = useT().activity.notify;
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
    { id: "critical", label: n.levels.critical },
    { id: "warning", label: n.levels.warning },
    { id: "info", label: n.levels.info },
  ];

  return (
    <section className="card notify-settings">
      <h2>{n.title}</h2>
      <label className="toggle">
        <input type="checkbox" checked={s.system} onChange={(e) => update({ system: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>{n.system}</strong>
          <small>{n.systemHint}</small>
        </div>
      </label>
      <div className={`notify-group ${s.system ? "" : "disabled"}`}>
        <span className="footer-label">{n.about}</span>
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
            <strong>{n.resolved}</strong>
            <small>{n.resolvedHint}</small>
          </div>
        </label>
        <label className="toggle">
          <input type="checkbox" checked={s.onlyInBackground} onChange={(e) => update({ onlyInBackground: e.target.checked })} disabled={!s.system} />
          <span className="toggle-track" />
          <div>
            <strong>{n.background}</strong>
            <small>{n.backgroundHint}</small>
          </div>
        </label>
        <button className="btn" onClick={() => activity.test()} disabled={!s.system}>{n.test}</button>
      </div>
      <p className="muted small">{n.footer}</p>
    </section>
  );
}

function icon(e: ActivityEvent) {
  if (e.kind === "resolved" || e.kind === "status") return "✓";
  if (e.kind === "action") return "↳";
  if (e.kind === "ai") return "✦";
  if (e.kind === "updates") return "↑";
  if (e.kind === "report") return "▤";
  return e.level === "critical" ? "!" : "•";
}

function dayLabel(ms: number, time: { today: string; yesterday: string }) {
  const d = new Date(ms);
  const today = new Date();
  const yesterday = new Date(Date.now() - 86_400_000);
  if (d.toDateString() === today.toDateString()) return time.today;
  if (d.toDateString() === yesterday.toDateString()) return time.yesterday;
  const label = d.toLocaleDateString(intlTag(), { weekday: "long", day: "numeric", month: "long" });
  return label.charAt(0).toUpperCase() + label.slice(1); // "lundi 9 novembre" → "Lundi 9 novembre"
}

export function timeLabel(ms: number) {
  return new Date(ms).toLocaleTimeString(intlTag(), { hour: "2-digit", minute: "2-digit" });
}

/** "5 min ago" / "il y a 5 min", in the current language. */
export function agoLabel(ms: number) {
  const t = getT();
  const m = Math.round((Date.now() - ms) / 60_000);
  if (m < 1) return t.activity.ago.justNow;
  if (m < 60) return t.common.time.minutesAgo(m);
  const h = Math.round(m / 60);
  return h < 24 ? t.activity.ago.hours(h) : t.activity.ago.days(Math.round(h / 24));
}
