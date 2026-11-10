import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { useT } from "../i18n";
import { endProcesses } from "../lib/control";
import { barFill, bytes, pct } from "../lib/format";
import {
  THRESHOLDS,
  cameBack,
  freed,
  optimizerApi,
  runWhen,
  useOptimizer,
  usedPct,
  type Lever,
  type Run,
} from "../lib/optimizer";
import { useVisibleInterval } from "../hooks/useVisibleInterval";
import { Select, type SelectOption } from "./Select";
import "./optimizer.css";

/** Under this, a run "barely helped" (same as vigil-core SMALL_GAIN). */
const SMALL_GAIN = 150 * 1024 * 1024;

/** The optimizer card of the Memory view. */
export function MemoryOptimizer() {
  const t = useT().optimizer;
  const v = useOptimizer();
  const [purge, setPurge] = useState(false);
  const [last, setLast] = useState<Run | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Levers change with the apps: refresh them now and then while visible.
  useVisibleInterval(() => optimizerApi.refresh(), 15_000);

  if (!v) return null;
  // The run shown under the button follows its follow-up measurement.
  const shown = last ? (v.runs.find((r) => r.atMs === last.atMs) ?? last) : null;

  const run = async () => {
    setError(null);
    try {
      setLast(await optimizerApi.run(purge && v.elevated));
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <section className="card optimizer">
      <header className="card-head">
        <h2>{t.title}</h2>
        <span className={`opt-live-chip ${v.settings.enabled ? "on" : ""}`}>
          {v.settings.enabled ? t.live.on(v.settings.threshold) : `${t.live.title} · ${t.live.off}`}
        </span>
      </header>
      <p className="opt-explain">{t.explain}</p>

      <div className="opt-actions">
        <button className="btn primary" disabled={v.running} onClick={run}>
          {v.running ? t.running : t.freeNow}
        </button>
        <label className={`opt-check ${v.elevated ? "" : "disabled"}`} title={v.elevated ? t.purgeHint : t.purgeNeedsAdmin}>
          <input type="checkbox" disabled={!v.elevated} checked={purge && v.elevated} onChange={(e) => setPurge(e.target.checked)} />
          <span>
            {t.purge}
            <small>{v.elevated ? t.purgeHint : t.purgeNeedsAdmin}</small>
          </span>
        </label>
      </div>

      <AnimatePresence initial={false}>
        {shown && (
          <motion.div key={shown.atMs} className="opt-result" initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>
            <RunResult run={shown} />
          </motion.div>
        )}
      </AnimatePresence>
      {error && <p className="notice">{error}</p>}

      <LiveControl />
      <Levers levers={v.levers} />
      <History runs={v.runs} />
    </section>
  );
}

function RunResult({ run }: { run: Run }) {
  const r = useT().optimizer.result;
  const f = freed(run);
  const back = cameBack(run);
  return (
    <>
      <div className="opt-result-head">
        <strong className="opt-freed">{r.freed(bytes(f))}</strong>
        {run.after && <span className="muted">{r.from(pct(usedPct(run.before)), pct(usedPct(run.after)))}</span>}
      </div>
      {run.after && (
        <div className="opt-bars" aria-hidden>
          <span className="opt-bar before" style={barFill(usedPct(run.before))} />
          <span className="opt-bar after" style={barFill(usedPct(run.after))} />
        </div>
      )}
      <ul className="opt-facts">
        <li>{run.apps === 0 ? r.none : r.apps(run.apps)}</li>
        {run.apps > 0 && f < SMALL_GAIN && <li>{r.small}</li>}
        {run.refused > 0 && <li className="muted">{r.refused(run.refused)}</li>}
        {run.standby === true && <li>{r.standbyDone}</li>}
        {run.standby === false && <li className="muted">{r.standbyRefused}</li>}
        <li className="muted">{back === null ? r.laterPending : back > 0 ? r.later(bytes(back)) : r.laterNone}</li>
        {(run.commitPct ?? 0) >= 85 && <li className="opt-commit">{r.commit}</li>}
      </ul>
    </>
  );
}

/**
 * Live mode on/off and threshold. Used here and in Settings: both read the
 * same store, so they never disagree.
 */
export function LiveControl({ compact = false }: { compact?: boolean }) {
  const t = useT().optimizer.live;
  const v = useOptimizer();
  if (!v) return null;
  const s = v.settings;
  const options: SelectOption<string>[] = THRESHOLDS.map((p) => ({ value: String(p), label: t.thresholdValue(p) }));
  return (
    <div className={`opt-live ${compact ? "compact" : ""}`}>
      {!compact && <h3>{t.title}</h3>}
      <label className="toggle">
        <input type="checkbox" checked={s.enabled} onChange={(e) => optimizerApi.setSettings({ ...s, enabled: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>{t.toggle}</strong>
          <small>{t.hint}</small>
        </div>
      </label>
      <div className="setting-row" style={s.enabled ? undefined : { opacity: 0.5, pointerEvents: "none" }}>
        <strong>{t.threshold}</strong>
        <Select label={t.threshold} value={String(s.threshold)} options={options} onChange={(p) => optimizerApi.setSettings({ ...s, threshold: Number(p) })} />
      </div>
    </div>
  );
}

function Levers({ levers }: { levers: Lever[] }) {
  const t = useT().optimizer;
  const l = t.levers;
  const [pending, setPending] = useState<Lever | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<Set<string>>(() => new Set());

  const confirm = async () => {
    if (!pending) return;
    setBusy(true);
    try {
      if (pending.kind === "virtualMachine") await optimizerApi.wslShutdown();
      else {
        await endProcesses(pending.pids, true);
        optimizerApi.forgetLever(pending.key);
        await optimizerApi.refresh();
      }
      setDone((d) => new Set(d).add(pending.key));
    } finally {
      setBusy(false);
      setPending(null);
    }
  };

  const why = (x: Lever) =>
    x.kind === "leak" ? l.leak : x.kind === "virtualMachine" ? l.virtualMachine : l.idleApp(t.history.idleFor(Math.round(x.idleMs / 60_000)));

  return (
    <div className="opt-levers">
      <h3>{l.title}</h3>
      <p className="muted small">{l.hint}</p>
      {levers.length === 0 ? (
        <p className="muted small">{l.none}</p>
      ) : (
        <ul>
          {levers.map((x) => (
            <li key={x.key} className={`opt-lever kind-${x.kind}`}>
              <div>
                <strong>{x.name}</strong> <span className="muted">{bytes(x.memory)}</span>
                <small>{why(x)}</small>
              </div>
              {done.has(x.key) ? (
                <span className="muted small">{l.done}</span>
              ) : (
                <button className="btn danger-ghost" onClick={() => setPending(x)}>
                  {x.kind === "virtualMachine" ? l.shutdown : l.close}
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      <AnimatePresence>
        {pending && (
          <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setPending(null)}>
            <motion.div className="modal" initial={{ scale: 0.96, y: 10 }} animate={{ scale: 1, y: 0 }} exit={{ scale: 0.96, y: 10 }} onClick={(e) => e.stopPropagation()}>
              <h2>{pending.kind === "virtualMachine" ? l.confirmWsl : l.confirmClose(pending.name)}</h2>
              <p className="muted">{pending.kind === "virtualMachine" ? l.confirmWslDetail : l.confirmCloseDetail}</p>
              <div className="modal-actions">
                <button className="btn ghost" onClick={() => setPending(null)}>{l.cancel}</button>
                <button className="btn danger" disabled={busy} onClick={confirm}>
                  {pending.kind === "virtualMachine" ? l.shutdown : l.close}
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

function History({ runs }: { runs: Run[] }) {
  const t = useT().optimizer;
  const h = t.history;
  return (
    <div className="opt-history">
      <h3>{h.title}</h3>
      {runs.length === 0 ? (
        <p className="muted small">{h.empty}</p>
      ) : (
        <ul>
          {runs.slice(0, 6).map((r) => {
            const back = cameBack(r);
            return (
              <li key={r.atMs}>
                <span className={`opt-trigger t-${r.trigger}`}>{h.trigger[r.trigger]}</span>
                <span>{h.line(t.result.apps(r.apps), bytes(freed(r)))}</span>
                {back !== null && back > 0 && <span className="muted">{h.back(bytes(back))}</span>}
                <span className="muted opt-when">{runWhen(r.atMs)}</span>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
