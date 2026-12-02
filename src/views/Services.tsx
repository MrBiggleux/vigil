import { AnimatePresence, motion } from "motion/react";
import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import type { RequestAi } from "../App";
import { ChevronIcon, SearchIcon, SparkleIcon } from "../components/Icons";
import { useT } from "../i18n";
import { bytes } from "../lib/format";
import { servicesApi, stateLabel, type Risk, type ServiceAction, type ServiceRow, type StartType } from "../lib/services";
import { setServicesSnapshot } from "../lib/servicesStore";
import { DeletedServices, RemovalPanel } from "../components/ServiceRemoval";

type Filter = "all" | "running" | "stopped" | "thirdParty" | "auto" | "advice" | "orphans";

const FILTERS: Filter[] = ["all", "running", "stopped", "auto", "thirdParty", "advice", "orphans"];

const RISK_CLASS: Record<Risk, string> = {
  essential: "risk-essential",
  careful: "risk-careful",
  safe: "risk-safe",
  onDemand: "risk-ondemand",
};

const SETTABLE: StartType[] = ["automatic", "automaticDelayed", "manual", "disabled"];

interface Pending {
  service: ServiceRow;
  title: string;
  detail: string;
  run: () => Promise<string>;
}

export function Services({ onAskAi }: { onAskAi: RequestAi }) {
  const all = useT();
  const t = all.services;
  const [rows, setRows] = useState<ServiceRow[] | null>(null);
  const [elevated, setElevated] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [messages, setMessages] = useState<Record<string, { ok: boolean; text: string }>>({});
  const [pending, setPending] = useState<Pending | null>(null);
  // Bumped after a removal or a restore: the removal panel and the deleted list re-check.
  const [version, setVersion] = useState(0);
  // A deleted service leaves the list: its result is shown above it instead.
  const [notice, setNotice] = useState<string | null>(null);
  const q = useDeferredValue(query.trim().toLowerCase());

  const load = useCallback(() => {
    setVersion((v) => v + 1);
    servicesApi
      .list()
      .then((v) => {
        setRows(v.services);
        setElevated(v.elevated);
        setServicesSnapshot(v.services);
      })
      .catch((e) => setError(String(e)));
  }, []);
  useEffect(load, [load]);

  const shown = useMemo(() => {
    if (!rows) return [];
    return rows.filter((s) => {
      if (q && !`${s.displayName} ${s.name} ${s.description}`.toLowerCase().includes(q)) return false;
      switch (filter) {
        case "running":
          return s.state === "Running";
        case "stopped":
          return s.state === "Stopped";
        case "thirdParty":
          return s.thirdParty;
        case "auto":
          return s.startType === "automatic" || s.startType === "automaticDelayed";
        case "orphans":
          return s.orphan;
        case "advice":
          return (s.advice?.risk === "safe" || s.advice?.risk === "onDemand") && s.startType !== "disabled";
        default:
          return true;
      }
    });
  }, [rows, filter, q]);

  const running = rows?.filter((s) => s.state === "Running").length ?? 0;
  const third = rows?.filter((s) => s.thirdParty).length ?? 0;

  const execute = async (s: ServiceRow, run: () => Promise<string>) => {
    setBusy(s.name);
    try {
      const text = await run();
      setMessages((m) => ({ ...m, [s.name]: { ok: true, text } }));
    } catch (e) {
      setMessages((m) => ({ ...m, [s.name]: { ok: false, text: String(e) } }));
    } finally {
      setBusy(null);
      load();
    }
  };

  const act = (s: ServiceRow, action: ServiceAction) => {
    const run = () => servicesApi.control(s, action);
    if (action === "stop" || action === "restart") {
      setPending({
        service: s,
        title: action === "stop" ? t.confirm.stop(s.displayName) : t.confirm.restart(s.displayName),
        detail:
          (s.advice?.risk === "careful" ? `${s.advice.tip} ` : "") +
          (s.sharedProcess ? t.confirm.sharedProcess : ""),
        run,
      });
    } else {
      execute(s, run);
    }
  };

  const setStart = (s: ServiceRow, start: StartType) => {
    const run = () => servicesApi.setStart(s, start);
    if (start === "disabled") {
      setPending({
        service: s,
        title: t.confirm.disable(s.displayName),
        detail: t.confirm.disableDetail(s.advice?.tip ?? null),
        run,
      });
    } else {
      execute(s, run);
    }
  };

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{t.title}</h1>
          <p className="muted">
            {t.subtitle}
            {rows && t.counts(rows.length, running, third)}
          </p>
        </div>
        <button className="btn ai-cta" onClick={() => onAskAi({})}>
          <SparkleIcon width={15} height={15} /> {t.askAi}
        </button>
      </header>

      {!elevated && rows && (
        <div className="admin-banner">
          <span>🛡</span>
          <div>
            <strong>{t.adminTitle}</strong>
            <p className="muted small">{t.adminHint}</p>
          </div>
          <button className="btn" onClick={() => servicesApi.relaunchAsAdmin().then(load).catch((e) => setError(String(e)))}>
            {t.restartAsAdmin}
          </button>
        </div>
      )}
      {error && <p className="notice error">{error}</p>}
      {notice && (
        <p className="notice" role="status">
          {notice}{" "}
          <button className="link small" onClick={() => setNotice(null)}>
            ✕
          </button>
        </p>
      )}

      <div className="toolbar">
        <label className="search">
          <SearchIcon />
          <input placeholder={t.search} value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <div className="chips left">
          {FILTERS.map((f) => (
            <button key={f} className={`chip ${filter === f ? "selected" : ""}`} onClick={() => setFilter(f)}>
              {t.filters[f]}
            </button>
          ))}
        </div>
      </div>

      <div className="card table services-table">
        <div className="svc-row svc-header">
          <span>{t.columns.service}</span>
          <span>{t.columns.status}</span>
          <span>{t.columns.starts}</span>
          <span className="num">{t.columns.memory}</span>
        </div>
        {!rows && !error && <p className="empty">{t.reading}</p>}
        {rows && shown.length === 0 && <p className="empty">{t.noMatch}</p>}
        {shown.map((s) => {
          const isOpen = open === s.name;
          const msg = messages[s.name];
          const essential = s.advice?.risk === "essential";
          return (
            <div key={s.name} className={`app-entry ${isOpen ? "open" : ""}`}>
              <button className="svc-row" onClick={() => setOpen(isOpen ? null : s.name)}>
                <span className="svc-name">
                  <ChevronIcon className="chev" />
                  <span className={`state-dot st-${s.state.replace(/\s/g, "").toLowerCase()}`} />
                  <span className="name-text">
                    {s.displayName}
                    {s.thirdParty && <span className="count">{t.thirdParty}</span>}
                    {s.orphan && <span className="svc-orphan" title={t.orphanTip}>{t.orphan}</span>}
                    {s.advice && <span className={`risk ${RISK_CLASS[s.advice.risk]}`}>{t.risk[s.advice.risk]}</span>}
                  </span>
                </span>
                <span className="muted">{stateLabel(all, s.state)}</span>
                <span className="muted">{t.start[s.startType]}</span>
                <span className="num">{s.memory > 0 ? (s.sharedProcess ? `${bytes(s.memory)}*` : bytes(s.memory)) : "—"}</span>
              </button>
              <AnimatePresence initial={false}>
                {isOpen && (
                  <motion.div
                    className="app-detail"
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.2 }}
                  >
                    <div className="app-detail-inner">
                      {s.advice && (
                        <div className={`svc-advice ${RISK_CLASS[s.advice.risk]}`}>
                          <strong>{s.advice.summary}</strong>
                          <span>{s.advice.tip}</span>
                        </div>
                      )}
                      <div className="app-summary-row">
                        {s.description ? <p className="muted">{s.description}</p> : <span />}
                        <button className="ask-ai" onClick={() => onAskAi({ serviceName: s.name })}>
                          <SparkleIcon width={13} height={13} /> {t.askAbout(s.displayName)}
                        </button>
                      </div>
                      <dl className="facts svc-facts">
                        <div><dt>{t.facts.name}</dt><dd className="mono">{s.name}</dd></div>
                        <div><dt>{t.facts.runsAs}</dt><dd>{s.account || "—"}</dd></div>
                        <div><dt>{t.facts.process}</dt><dd>{s.pid ? `PID ${s.pid}${s.sharedProcess ? t.facts.shared : ""}` : t.facts.notRunning}</dd></div>
                        <div className="wide"><dt>{t.facts.program}</dt><dd className="mono">{s.binaryPath || "—"}</dd></div>
                      </dl>
                      {s.sharedProcess && s.memory > 0 && (
                        <p className="muted small">{t.sharedMemoryNote}</p>
                      )}
                      <div className="svc-actions">
                        {s.state !== "Running" && s.state !== "Paused" && (
                          <button className="btn primary" disabled={busy === s.name || s.startType === "disabled"} onClick={() => act(s, "start")}>
                            {t.actions.start}
                          </button>
                        )}
                        {s.state === "Paused" && <button className="btn" disabled={busy === s.name} onClick={() => act(s, "resume")}>{t.actions.resume}</button>}
                        {s.state === "Running" && (
                          <>
                            <button className="btn" disabled={busy === s.name || !s.canStop || essential} onClick={() => act(s, "restart")}>{t.actions.restart}</button>
                            <button className="btn danger-ghost" disabled={busy === s.name || !s.canStop || essential} onClick={() => act(s, "stop")}>{t.actions.stop}</button>
                            {s.canPause && <button className="btn" disabled={busy === s.name} onClick={() => act(s, "pause")}>{t.actions.pause}</button>}
                          </>
                        )}
                        <span className="svc-start">
                          <span className="footer-label">{t.starts}</span>
                          <div className="segmented small">
                            {SETTABLE.map((st) => (
                              <button
                                key={st}
                                className={s.startType === st ? "on" : ""}
                                disabled={busy === s.name || s.startType === "system" || (essential && st === "disabled")}
                                onClick={() => s.startType !== st && setStart(s, st)}
                              >
                                {t.start[st]}
                              </button>
                            ))}
                          </div>
                        </span>
                        {busy === s.name && <span className="muted small">{t.working}</span>}
                      </div>
                      {msg && <p className={`small status-line ${msg.ok ? "ok" : "error"}`}>{msg.text}</p>}
                      <RemovalPanel
                        service={s}
                        version={version}
                        onDisable={() => setStart(s, "disabled")}
                        onRelaunch={() => servicesApi.relaunchAsAdmin().then(load).catch((e) => setError(String(e)))}
                        onDone={(ok, text) => {
                          setMessages((m) => ({ ...m, [s.name]: { ok, text } }));
                          if (ok) setNotice(`${s.displayName} — ${text}`);
                          load();
                        }}
                      />
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          );
        })}
      </div>

      <DeletedServices
        version={version}
        elevated={elevated}
        onChanged={(ok, text) => {
          if (!ok) setError(text);
          else {
            setError(null);
            if (text) setNotice(text);
          }
          load();
        }}
      />

      <AnimatePresence>
        {pending && (
          <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setPending(null)}>
            <motion.div className="modal" initial={{ scale: 0.96, y: 10 }} animate={{ scale: 1, y: 0 }} exit={{ scale: 0.96, y: 10 }} onClick={(e) => e.stopPropagation()}>
              <h2>{pending.title}</h2>
              <p className="muted">{pending.detail || t.confirm.defaultDetail}</p>
              <div className="modal-actions">
                <button className="btn ghost" onClick={() => setPending(null)}>{all.common.cancel}</button>
                <button
                  className="btn danger"
                  onClick={() => {
                    const p = pending;
                    setPending(null);
                    execute(p.service, p.run);
                  }}
                >
                  {t.confirm.confirm}
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
