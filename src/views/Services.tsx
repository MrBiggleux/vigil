import { AnimatePresence, motion } from "motion/react";
import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import type { RequestAi } from "../App";
import { ChevronIcon, SearchIcon, SparkleIcon } from "../components/Icons";
import { bytes } from "../lib/format";
import { START_LABELS, servicesApi, type Risk, type ServiceAction, type ServiceRow, type StartType } from "../lib/services";
import { setServicesSnapshot } from "../lib/servicesStore";

type Filter = "all" | "running" | "stopped" | "thirdParty" | "auto" | "advice";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "running", label: "Running" },
  { id: "stopped", label: "Stopped" },
  { id: "auto", label: "Start with Windows" },
  { id: "thirdParty", label: "Not from Microsoft" },
  { id: "advice", label: "Worth reviewing" },
];

const RISK: Record<Risk, { label: string; cls: string }> = {
  essential: { label: "Essential", cls: "risk-essential" },
  careful: { label: "Be careful", cls: "risk-careful" },
  safe: { label: "Safe to change", cls: "risk-safe" },
  onDemand: { label: "Start when needed", cls: "risk-ondemand" },
};

const SETTABLE: StartType[] = ["automatic", "automaticDelayed", "manual", "disabled"];

interface Pending {
  service: ServiceRow;
  title: string;
  detail: string;
  run: () => Promise<string>;
}

export function Services({ onAskAi }: { onAskAi: RequestAi }) {
  const [rows, setRows] = useState<ServiceRow[] | null>(null);
  const [elevated, setElevated] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [messages, setMessages] = useState<Record<string, { ok: boolean; text: string }>>({});
  const [pending, setPending] = useState<Pending | null>(null);
  const q = useDeferredValue(query.trim().toLowerCase());

  const load = useCallback(() => {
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
        title: `${action === "stop" ? "Stop" : "Restart"} “${s.displayName}”?`,
        detail:
          (s.advice?.risk === "careful" ? `${s.advice.tip} ` : "") +
          (s.sharedProcess ? "It shares a process with other Windows services; only this service is affected." : ""),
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
        title: `Disable “${s.displayName}”?`,
        detail: `It won't be able to start at all, even when something needs it. ${s.advice?.tip ?? "You can set it back to Manual at any time."}`,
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
          <h1>Services</h1>
          <p className="muted">
            Programs that run in the background without a window — some from Windows, some installed by other software.
            {rows && ` ${rows.length} services, ${running} running, ${third} not from Microsoft.`}
          </p>
        </div>
        <button className="btn ai-cta" onClick={() => onAskAi({})}>
          <SparkleIcon width={15} height={15} /> Which can I turn off?
        </button>
      </header>

      {!elevated && rows && (
        <div className="admin-banner">
          <span>🛡</span>
          <div>
            <strong>Changing services needs administrator rights.</strong>
            <p className="muted small">You can browse everything now. To start, stop or reconfigure services, restart Vigil as administrator.</p>
          </div>
          <button className="btn" onClick={() => servicesApi.relaunchAsAdmin().catch((e) => setError(String(e)))}>
            Restart as administrator
          </button>
        </div>
      )}
      {error && <p className="notice error">{error}</p>}

      <div className="toolbar">
        <label className="search">
          <SearchIcon />
          <input placeholder="Find a service…" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <div className="chips left">
          {FILTERS.map((f) => (
            <button key={f.id} className={`chip ${filter === f.id ? "selected" : ""}`} onClick={() => setFilter(f.id)}>
              {f.label}
            </button>
          ))}
        </div>
      </div>

      <div className="card table services-table">
        <div className="svc-row svc-header">
          <span>Service</span>
          <span>Status</span>
          <span>Starts</span>
          <span className="num">Memory</span>
        </div>
        {!rows && !error && <p className="empty">Reading services…</p>}
        {rows && shown.length === 0 && <p className="empty">No service matches.</p>}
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
                    {s.thirdParty && <span className="count">3rd party</span>}
                    {s.advice && <span className={`risk ${RISK[s.advice.risk].cls}`}>{RISK[s.advice.risk].label}</span>}
                  </span>
                </span>
                <span className="muted">{s.state}</span>
                <span className="muted">{START_LABELS[s.startType]}</span>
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
                        <div className={`svc-advice ${RISK[s.advice.risk].cls}`}>
                          <strong>{s.advice.summary}</strong>
                          <span>{s.advice.tip}</span>
                        </div>
                      )}
                      {s.description && <p className="muted">{s.description}</p>}
                      <dl className="facts svc-facts">
                        <div><dt>Name</dt><dd className="mono">{s.name}</dd></div>
                        <div><dt>Runs as</dt><dd>{s.account || "—"}</dd></div>
                        <div><dt>Process</dt><dd>{s.pid ? `PID ${s.pid}${s.sharedProcess ? " · shared with other services" : ""}` : "Not running"}</dd></div>
                        <div className="wide"><dt>Program</dt><dd className="mono">{s.binaryPath || "—"}</dd></div>
                      </dl>
                      {s.sharedProcess && s.memory > 0 && (
                        <p className="muted small">* Memory of the shared host process, not of this service alone.</p>
                      )}
                      <div className="svc-actions">
                        {s.state !== "Running" && s.state !== "Paused" && (
                          <button className="btn primary" disabled={busy === s.name || s.startType === "disabled"} onClick={() => act(s, "start")}>
                            Start
                          </button>
                        )}
                        {s.state === "Paused" && <button className="btn" disabled={busy === s.name} onClick={() => act(s, "resume")}>Resume</button>}
                        {s.state === "Running" && (
                          <>
                            <button className="btn" disabled={busy === s.name || !s.canStop || essential} onClick={() => act(s, "restart")}>Restart</button>
                            <button className="btn danger-ghost" disabled={busy === s.name || !s.canStop || essential} onClick={() => act(s, "stop")}>Stop</button>
                            {s.canPause && <button className="btn" disabled={busy === s.name} onClick={() => act(s, "pause")}>Pause</button>}
                          </>
                        )}
                        <span className="svc-start">
                          <span className="footer-label">Starts</span>
                          <div className="segmented small">
                            {SETTABLE.map((t) => (
                              <button
                                key={t}
                                className={s.startType === t ? "on" : ""}
                                disabled={busy === s.name || s.startType === "system" || (essential && t === "disabled")}
                                onClick={() => s.startType !== t && setStart(s, t)}
                              >
                                {START_LABELS[t]}
                              </button>
                            ))}
                          </div>
                        </span>
                        {busy === s.name && <span className="muted small">Working…</span>}
                      </div>
                      {msg && <p className={`small status-line ${msg.ok ? "ok" : "error"}`}>{msg.text}</p>}
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          );
        })}
      </div>

      <AnimatePresence>
        {pending && (
          <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setPending(null)}>
            <motion.div className="modal" initial={{ scale: 0.96, y: 10 }} animate={{ scale: 1, y: 0 }} exit={{ scale: 0.96, y: 10 }} onClick={(e) => e.stopPropagation()}>
              <h2>{pending.title}</h2>
              <p className="muted">{pending.detail || "Apps relying on it may stop working until it runs again."}</p>
              <div className="modal-actions">
                <button className="btn ghost" onClick={() => setPending(null)}>Cancel</button>
                <button
                  className="btn danger"
                  onClick={() => {
                    const p = pending;
                    setPending(null);
                    execute(p.service, p.run);
                  }}
                >
                  Confirm
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
