import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { RequestAi } from "../App";
import { useVisibleInterval } from "../hooks/useVisibleInterval";
import { SparkleIcon } from "../components/Icons";
import { LineChart, type ChartBand, type Series } from "../components/LineChart";
import { intlTag, useT } from "../i18n";
import { useActivity } from "../lib/activity";
import { bytes, pct, rate } from "../lib/format";
import { historyApi, type Episode, type Moment, type Timeline as TimelineData } from "../lib/history";
import type { BgActivity } from "../lib/types";
import "./timeline.css";
import "./background.css";

type Range = "h1" | "h6" | "h24" | "d7";
const RANGES: Record<Range, number> = { h1: 3600_000, h6: 6 * 3600_000, h24: 24 * 3600_000, d7: 7 * 24 * 3600_000 };
const REFRESH_MS = 60_000;
/** Journal events this close to the picked moment are shown with it. */
const EVENT_WINDOW_MS = 10 * 60_000;

/** "today 14:32", "yesterday 09:05", "Tue 4 Nov 14:32". */
function useWhen() {
  const t = useT().timeline;
  return (ms: number) => {
    const tag = intlTag();
    const d = new Date(ms);
    const time = d.toLocaleTimeString(tag, { hour: "2-digit", minute: "2-digit" });
    const day = (x: Date) => x.toDateString();
    const today = new Date();
    const yesterday = new Date(today.getTime() - 86_400_000);
    if (day(d) === day(today)) return `${t.today} ${time}`;
    if (day(d) === day(yesterday)) return `${t.yesterday} ${time}`;
    return `${d.toLocaleDateString(tag, { weekday: "short", day: "numeric", month: "short" })} ${time}`;
  };
}

/** "21 h 40", "35 min". */
function hours(ms: number): string {
  const m = Math.round(ms / 60_000);
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 ? `${h} h ${String(m % 60).padStart(2, "0")}` : `${h} h`;
}

/**
 * "Why was my PC slow at 14:32?": the measures of the past hours or days, the
 * slowdowns Vigil found in them, and what was running at any moment.
 */
export function Timeline({ onAskAi }: { onAskAi: RequestAi }) {
  const all = useT();
  const t = all.timeline;
  const when = useWhen();
  const [range, setRange] = useState<Range>("h24");
  const [data, setData] = useState<TimelineData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  const [moment, setMoment] = useState<Moment | null | "loading">(null);

  // Reload when the period changes, then every minute: the newest samples arrive.
  // `request` numbers the loads: an answer to an older one is ignored.
  const request = useRef(0);
  const reload = () => {
    const id = ++request.current;
    const to = Date.now();
    historyApi
      .timeline(to - RANGES[range], to)
      .then((d) => id === request.current && (setData(d), setError(null)))
      .catch((e) => id === request.current && setError(String(e)));
  };
  useEffect(() => {
    reload();
    return () => {
      request.current++;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [range, all]);
  // Hidden or minimised: no reading of history files for nobody.
  useVisibleInterval(reload, REFRESH_MS, [range, all]);

  useEffect(() => {
    if (picked === null) return setMoment(null);
    let live = true;
    setMoment("loading");
    historyApi.moment(picked).then((m) => live && setMoment(m));
    return () => {
      live = false;
    };
  }, [picked, all]);

  const times = useMemo(() => data?.points.map((p) => p.t) ?? [], [data]);
  const bands: ChartBand[] = useMemo(
    () => [
      ...(data?.gaps.map((g) => ({ ...g, kind: "gap" })) ?? []),
      ...(data?.episodes.map((e) => ({ from: e.from, to: e.to, kind: "episode" })) ?? []),
    ],
    [data],
  );
  const load: Series[] = useMemo(() => {
    const p = data?.points ?? [];
    const c = t.charts;
    const s: Series[] = [
      { id: "cpu", label: c.cpu, color: "var(--m-cpu)", values: p.map((x) => x.cpu) },
      { id: "memory", label: c.memory, color: "var(--m-memory)", values: p.map((x) => x.memory) },
    ];
    if (p.some((x) => x.commit !== null)) s.push({ id: "commit", label: c.commit, color: "var(--m-memory)", values: p.map((x) => x.commit), dashed: true });
    // Part of the processor line: the same colour, dashed (like virtual memory for memory).
    if (p.some((x) => (x.background ?? 0) >= 1))
      s.push({ id: "bg", label: all.background.timeline.series, color: "var(--m-cpu)", values: p.map((x) => x.background), dashed: true });
    return s;
  }, [data, t, all]);
  const hasBg = load.some((s) => s.id === "bg");
  const io: Series[] = useMemo(() => {
    const p = data?.points ?? [];
    return [
      { id: "disk", label: t.charts.disk, color: "var(--m-disk)", values: p.map((x) => x.disk) },
      {
        id: "net",
        label: t.charts.network,
        color: "var(--m-net, var(--series-4))",
        values: p.map((x) => (x.received === null || x.sent === null ? null : x.received + x.sent)),
      },
    ];
  }, [data, t]);

  const nearest = (ms: number) => {
    if (!times.length) return null;
    let best = 0;
    for (let i = 1; i < times.length; i++) if (Math.abs(times[i] - ms) < Math.abs(times[best] - ms)) best = i;
    return best;
  };
  const selected = picked === null ? null : nearest(picked);
  const pick = (i: number) => setPicked(times[i]);
  const showEpisode = (e: Episode) => setPicked(Math.round((e.from + e.to) / 2));

  const span = RANGES[range];
  const missing = data?.gaps.reduce((s, g) => s + Math.max(0, Math.min(g.to, data.to) - Math.max(g.from, data.from)), 0) ?? 0;
  const empty = data !== null && data.points.every((p) => p.cpu === null);

  return (
    <div className="view timeline-view">
      <header className="view-head">
        <div>
          <h1>{t.title}</h1>
          <p className="muted">{t.subtitle}</p>
        </div>
        <div className="head-actions">
          <div className="segmented" role="group" aria-label={t.rangeLabel}>
            {(Object.keys(RANGES) as Range[]).map((r) => (
              <button key={r} className={range === r ? "on" : ""} onClick={() => setRange(r)}>
                {t.ranges[r]}
              </button>
            ))}
          </div>
          <button className="btn ai-cta" onClick={() => onAskAi({})}>
            <SparkleIcon width={15} height={15} /> {all.common.askAi}
          </button>
        </div>
      </header>

      {error && <p className="notice">{error}</p>}

      {data && !empty && (
        <div className="tl-summary">
          <span className={`tl-pill ${data.episodes.length ? "warn" : "calm"}`}>{t.slowdownCount(data.episodes.length)}</span>
          <span className="muted small">{t.coverage(hours(span - missing), t.ranges[range])}</span>
          <span className="tl-legend-key">
            <i className="tl-key episode" /> {t.episodes.title}
            <i className="tl-key gap" /> {t.gap}
          </span>
        </div>
      )}

      {!data && !error && <p className="muted">{t.loading}</p>}
      {empty && <p className="empty">{t.noData}</p>}

      {data && !empty && (
        <div className="tl-layout">
          <div className="tl-main">
            <section className="card">
              <header className="card-head">
                <h2>{t.charts.load}</h2>
              </header>
              <LineChart
                series={load}
                times={times}
                format={(v) => pct(v)}
                max={100}
                height={220}
                label={t.charts.load}
                bands={bands}
                axis="clock"
                onPick={pick}
                selected={selected}
              />
              <p className="muted small tl-hint">
                {t.charts.loadHint}
                {hasBg && ` ${all.background.timeline.seriesHint}`}
              </p>
            </section>

            <section className="card">
              <header className="card-head">
                <h2>{t.charts.io}</h2>
              </header>
              <LineChart
                series={io}
                times={times}
                format={(v) => rate(v)}
                height={170}
                binary
                label={t.charts.io}
                bands={bands}
                axis="clock"
                onPick={pick}
                selected={selected}
              />
              <p className="muted small tl-hint">{t.charts.ioHint}</p>
            </section>

            <section className="card">
              <header className="card-head">
                <h2>{t.episodes.title}</h2>
              </header>
              <p className="muted small">{t.episodes.hint}</p>
              {data.episodes.length === 0 ? (
                <p className="empty">{t.episodes.none}</p>
              ) : (
                <ul className="tl-episodes">
                  {[...data.episodes].reverse().map((e) => (
                    <li key={e.from}>
                      <button className="tl-episode" onClick={() => showEpisode(e)}>
                        <span className="tl-episode-time">
                          {when(e.from)} · {hours(e.to - e.from)}
                        </span>
                        <strong>{e.title}</strong>
                        <span className="tl-strains">
                          {e.strains.map((s) => (
                            <span key={s} className={`tl-strain ${s}`}>{t.episodes.strains[s]}</span>
                          ))}
                          {e.background && <span className="bg-cause">{all.background.timeline.cause}</span>}
                        </span>
                        <p>{e.detail}</p>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          </div>

          <aside className="tl-side card">
            <MomentPanel moment={moment} picked={picked} when={when} />
          </aside>
        </div>
      )}
    </div>
  );
}

function MomentPanel({ moment, picked, when }: { moment: Moment | null | "loading"; picked: number | null; when: (ms: number) => string }) {
  const all = useT();
  const t = all.timeline;
  const { events } = useActivity();
  const nearby = useMemo(
    () =>
      picked === null
        ? []
        : events
            .filter((e) => Math.abs(e.atMs - picked) <= EVENT_WINDOW_MS)
            .sort((a, b) => a.atMs - b.atMs)
            .slice(0, 6),
    [events, picked],
  );

  if (picked === null) {
    return (
      <div className="tl-pick">
        <p>{t.moment.pick}</p>
        <p className="muted small">{t.moment.pickHint}</p>
      </div>
    );
  }

  const title = t.moment.title(when(picked));
  return (
    <AnimatePresence mode="wait">
      <motion.div key={picked} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.15 }}>
        <h2 className="tl-moment-title">{title.charAt(0).toUpperCase() + title.slice(1)}</h2>
        {moment === "loading" ? (
          <p className="muted small">{t.loading}</p>
        ) : moment === null ? (
          <p className="muted small">{t.moment.noSample}</p>
        ) : (
          <>
            <div className="tl-figures">
              <Figure label={t.moment.figures.cpu} value={pct(moment.point.cpu ?? 0)} color="var(--m-cpu)" />
              <Figure label={t.moment.figures.memory} value={pct(moment.point.memory ?? 0)} color="var(--m-memory)" />
              <Figure label={t.moment.figures.disk} value={rate(moment.point.disk ?? 0)} color="var(--m-disk)" />
              <Figure
                label={t.moment.figures.network}
                value={rate((moment.point.received ?? 0) + (moment.point.sent ?? 0))}
                color="var(--m-net, var(--series-4))"
              />
            </div>

            {moment.background && (
              <p className="bg-line">
                {all.background.timeline.moment(
                  all.background.activities[moment.background.activity as BgActivity]?.name ?? moment.background.name,
                  pct(moment.background.cpu),
                )}
              </p>
            )}

            {moment.episode && (
              <div className="tl-why">
                <span className="tl-why-label">{t.moment.during}</span>
                <strong>{moment.episode.title}</strong>
                <p>{moment.episode.detail}</p>
              </div>
            )}

            <h3>{t.moment.running}</h3>
            <p className="muted small">{t.moment.runningHint}</p>
            <ul className="tl-apps">
              {moment.apps.slice(0, 8).map((a) => (
                <li key={a.key}>
                  <span className="ellipsis">{a.name}</span>
                  <span className="num">{pct(a.cpu, a.cpu < 10 ? 1 : 0)}</span>
                  <span className="num">{bytes(a.memory)}</span>
                </li>
              ))}
            </ul>
          </>
        )}

        <h3>{t.moment.events}</h3>
        {nearby.length === 0 ? (
          <p className="muted small">{t.moment.noEvents}</p>
        ) : (
          <ul className="tl-events">
            {nearby.map((e) => (
              <li key={e.id} className={`lvl-${e.level}`}>
                <span className="tl-event-time">{new Date(e.atMs).toLocaleTimeString(intlTag(), { hour: "2-digit", minute: "2-digit" })}</span>
                <span>{e.title}</span>
              </li>
            ))}
          </ul>
        )}
      </motion.div>
    </AnimatePresence>
  );
}

function Figure({ label, value, color }: { label: string; value: string; color: string }) {
  return (
    <div className="tl-figure">
      <span className="tl-figure-label">
        <i style={{ background: color }} />
        {label}
      </span>
      <strong>{value}</strong>
    </div>
  );
}
