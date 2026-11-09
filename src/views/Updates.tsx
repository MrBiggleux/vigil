import { AnimatePresence, motion } from "motion/react";
import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import type { RequestAi } from "../App";
import { SearchIcon, SparkleIcon } from "../components/Icons";
import { bytes } from "../lib/format";
import {
  appKey,
  latestOfMajor,
  majorOf,
  MANAGER_LABEL,
  softwareApi,
  wantsUpdate,
  type DetailField,
  type InstallerFile,
  type Policy,
  type SoftwareApp,
  type SoftwareView,
} from "../lib/software";
import { onSoftwareSettings, setSoftwareSnapshot } from "../lib/softwareStore";
import { agoLabel } from "./Activity";
import type { SettingsTab } from "../components/SettingsDialog";

type Tab = "updates" | "all" | "held" | "downloaded";
type Phase = { state: "running"; line: string } | { state: "done"; ok: boolean; line: string };

export function Updates({ onAskAi, onOpenSettings }: { onAskAi: RequestAi; onOpenSettings: (tab: SettingsTab) => void }) {
  const [view, setView] = useState<SoftwareView | null>(null);
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("updates");
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [phases, setPhases] = useState<Record<string, Phase>>({});
  const [updateAll, setUpdateAll] = useState<{ done: number; total: number; current: string } | null>(null);
  const [icons, setIcons] = useState<Map<string, string>>(new Map());
  const q = useDeferredValue(query.trim().toLowerCase());
  const [installers, setInstallers] = useState<InstallerFile[]>([]);
  const loadInstallers = useCallback(() => softwareApi.installers().then(setInstallers).catch(() => {}), []);
  useEffect(() => {
    loadInstallers();
  }, [loadInstallers]);

  const scan = useCallback(async () => {
    setScanning(true);
    setError(null);
    try {
      const s = await softwareApi.scan();
      setView((v) => (v ? { ...v, scan: s } : v));
    } catch (e) {
      setError(String(e));
    } finally {
      setScanning(false);
    }
  }, []);

  useEffect(() => {
    softwareApi.state().then((v) => {
      setView(v);
      // Never checked yet (or a cache older than a day): check now.
      if (!v.scan || Date.now() - v.scan.refreshedMs > 86_400_000) scan();
    });
    softwareApi.icons().then((list) => setIcons(new Map(list.map((i) => [i.name.toLowerCase(), i.url]))));
    const offScan = softwareApi.onScan((s) => setView((v) => (v ? { ...v, scan: s } : v)));
    // Sources or rules changed in the Settings dialog: take its settings.
    const offSettings = onSoftwareSettings((settings) => setView((v) => (v ? { ...v, settings } : v)));
    return () => {
      offScan();
      offSettings();
    };
  }, [scan]);

  const apps = view?.scan?.apps ?? [];
  const policies = view?.settings.policies ?? {};
  const policyOf = (a: SoftwareApp): Policy | undefined => policies[appKey(a)];
  const offered = apps.filter((a) => wantsUpdate(a, policyOf(a)));
  const held = apps.filter((a) => policyOf(a) && policyOf(a)!.mode !== "latest");
  useEffect(() => setSoftwareSnapshot(apps, policies), [apps, policies]);

  const shown = useMemo(() => {
    const base = tab === "updates" ? offered : tab === "held" ? held : apps;
    return q ? base.filter((a) => `${a.name} ${a.id} ${a.publisher ?? ""}`.toLowerCase().includes(q)) : base;
  }, [tab, offered, held, apps, q]);

  const setPolicy = (a: SoftwareApp, p: Policy) => {
    const key = appKey(a);
    setView((v) => {
      if (!v) return v;
      const next = { ...v.settings.policies };
      if (p.mode === "latest") delete next[key];
      else next[key] = p;
      return { ...v, settings: { ...v.settings, policies: next } };
    });
    softwareApi.setPolicy(key, p.mode === "latest" ? null : p);
  };

  const runUpgrade = async (a: SoftwareApp, version?: string) => {
    const key = appKey(a);
    setPhases((p) => ({ ...p, [key]: { state: "running", line: "Starting…" } }));
    let last = "";
    let ok = false;
    try {
      ok = await softwareApi.upgrade(a, version, (line) => {
        last = line;
        setPhases((p) => ({ ...p, [key]: { state: "running", line } }));
      });
    } catch (e) {
      last = String(e);
    }
    setPhases((p) => ({ ...p, [key]: { state: "done", ok, line: ok ? "Updated" : last || "Failed" } }));
    if (ok) {
      // Optimistic: reflect the new version until the next check.
      setView((v) =>
        v && v.scan
          ? {
              ...v,
              scan: {
                ...v.scan,
                apps: v.scan.apps.map((x) =>
                  appKey(x) === key
                    ? { ...x, installed_version: version ?? x.available_version, hasUpdate: false, available_version: version ? x.available_version : null }
                    : x,
                ),
              },
            }
          : v,
      );
    }
    return ok;
  };

  /** For installers that can't run silently: open the app's own setup wizard. */
  const runWizard = async (a: SoftwareApp, version?: string) => {
    const key = appKey(a);
    setPhases((p) => ({ ...p, [key]: { state: "running", line: "Getting the installer…" } }));
    try {
      await softwareApi.installInteractive(a, version, (line) => setPhases((p) => ({ ...p, [key]: { state: "running", line } })));
      setPhases((p) => ({ ...p, [key]: { state: "done", ok: true, line: "Installer opened — finish it in its window, then press Check now." } }));
    } catch (e) {
      setPhases((p) => ({ ...p, [key]: { state: "done", ok: false, line: String(e) } }));
    }
    loadInstallers();
  };

  const runInstaller = async (f: InstallerFile) => {
    try {
      await softwareApi.runInstaller(f.path);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  };

  /** Like Ressac: one at a time, following each app's rule. */
  const runUpdateAll = async () => {
    const targets = offered.filter((a) => a.can_upgrade);
    let done = 0;
    for (const a of targets) {
      setUpdateAll({ done, total: targets.length, current: a.name });
      const policy = policyOf(a);
      let version: string | undefined;
      if (policy?.mode === "major") {
        const target = latestOfMajor(await softwareApi.versions(a).catch(() => []), policy.major, a.installed_version);
        if (!target) {
          done++;
          continue;
        }
        version = target;
      }
      await runUpgrade(a, version);
      done++;
    }
    setUpdateAll(null);
    scan();
  };

  const selectedApp = apps.find((a) => appKey(a) === selected) ?? null;
  const iconFor = (a: SoftwareApp) => icons.get(a.name.toLowerCase());

  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Updates</h1>
          <p className="muted">
            {view?.scan
              ? `${offered.length} update${offered.length === 1 ? "" : "s"} available among ${apps.length} apps · checked ${agoLabel(view.scan.refreshedMs)}`
              : "Checking what is installed…"}
          </p>
        </div>
        <div className="head-actions">
          <button className="btn ai-cta" onClick={() => onAskAi({})}>
            <SparkleIcon width={15} height={15} /> Which updates matter?
          </button>
          <button className="btn" onClick={() => onOpenSettings("updates")} title="Background checks, sources, downloaded installers">Settings</button>
          <button className="btn" onClick={scan} disabled={scanning || !!updateAll}>{scanning ? "Checking…" : "Check now"}</button>
          <button className="btn primary" onClick={runUpdateAll} disabled={!!updateAll || offered.length === 0}>
            {updateAll ? `Updating ${updateAll.done + 1}/${updateAll.total}…` : `Update all (${offered.length})`}
          </button>
        </div>
      </header>

      {updateAll && (
        <div className="card update-all">
          <span>Updating <strong>{updateAll.current}</strong></span>
          <div className="volume-bar"><span style={{ width: `${(updateAll.done / updateAll.total) * 100}%` }} /></div>
        </div>
      )}
      {error && <p className="notice error">{error}</p>}
      {view?.scan?.errors.map((e) => (
        <p key={e.manager} className="notice">{e.manager !== "*" && <strong>{MANAGER_LABEL[e.manager] ?? e.manager}: </strong>}{e.message}</p>
      ))}

      <div className="toolbar">
        <div className="segmented">
          <button className={tab === "updates" ? "on" : ""} onClick={() => setTab("updates")}>Updates ({offered.length})</button>
          <button className={tab === "all" ? "on" : ""} onClick={() => setTab("all")}>All apps ({apps.length})</button>
          <button className={tab === "held" ? "on" : ""} onClick={() => setTab("held")}>Pinned & ignored ({held.length})</button>
          <button className={tab === "downloaded" ? "on" : ""} onClick={() => { setTab("downloaded"); loadInstallers(); }} title="Installers downloaded for updates that can't run silently">
            Downloaded ({installers.length})
          </button>
        </div>
        <label className="search">
          <SearchIcon />
          <input placeholder="Find an app…" value={query} onChange={(e) => setQuery(e.target.value)} />
        </label>
      </div>

      {tab === "downloaded" ? (
        <DownloadedList
          installers={installers.filter((f) => !q || `${f.name} ${f.id ?? ""}`.toLowerCase().includes(q))}
          appFor={(f) => apps.find((a) => a.id === f.id)}
          iconFor={iconFor}
          onRun={runInstaller}
          onReveal={() => softwareApi.openDownloads()}
          onCheck={scan}
          scanning={scanning}
        />
      ) : (
      <div className={`updates-layout ${selectedApp ? "with-detail" : ""}`}>
        <div className="card sw-list">
          {scanning && apps.length === 0 && <p className="empty">Asking winget and Chocolatey what is installed… (this takes a few seconds)</p>}
          {!scanning && shown.length === 0 && (
            <div className="empty-state">
              <h2>{tab === "updates" ? "Everything is up to date" : "Nothing here"}</h2>
              {tab === "updates" && <p className="muted">Vigil checks again in the background and tells you when something new arrives.</p>}
            </div>
          )}
          {shown.map((a) => {
            const key = appKey(a);
            const phase = phases[key];
            const policy = policyOf(a);
            return (
              <div key={key} className={`sw-row ${selected === key ? "selected" : ""}`} onClick={() => setSelected(selected === key ? null : key)}>
                <AppIcon name={a.name} url={iconFor(a)} />
                <div className="sw-main">
                  <strong className="ellipsis">{a.name}</strong>
                  <span className="muted small ellipsis">
                    {a.publisher ?? a.id} · {MANAGER_LABEL[a.manager] ?? a.manager}
                    {a.alsoIn.length > 0 && ` (also in ${a.alsoIn.map((m) => MANAGER_LABEL[m] ?? m).join(", ")})`}
                  </span>
                </div>
                {policy?.mode === "major" && <span className="risk risk-ondemand">Stays on {policy.major}.x</span>}
                {policy?.mode === "ignore" && <span className="risk risk-careful">Ignored</span>}
                <span className="sw-version">
                  {a.installed_version ?? "?"}
                  {a.hasUpdate && a.available_version && <span className="sw-arrow"> → <strong>{a.available_version}</strong></span>}
                </span>
                <span className="sw-action" onClick={(e) => e.stopPropagation()}>
                  {phase?.state === "running" ? (
                    <span className="sw-progress ellipsis" title={phase.line}><span className="scan-spinner tiny" /> {phase.line}</span>
                  ) : phase?.state === "done" ? (
                    phase.ok ? (
                      <span className="ok-text">✓ {phase.line === "Updated" ? "Updated" : "Wizard opened"}</span>
                    ) : (
                      <span className="sw-failed">
                        <span className="error-text" title={phase.line}>Failed</span>
                        {a.manager === "winget" && (
                          <button className="btn small-btn" title="Some installers can't run silently: open the app's own setup wizard instead" onClick={() => runWizard(a)}>
                            Use its wizard
                          </button>
                        )}
                      </span>
                    )
                  ) : wantsUpdate(a, policy) && a.can_upgrade ? (
                    <button className="btn small-btn" disabled={!!updateAll} onClick={() => runUpgrade(a)}>Update</button>
                  ) : null}
                </span>
              </div>
            );
          })}
        </div>

        <AnimatePresence>
          {selectedApp && (
            <motion.aside key={appKey(selectedApp)} className="card sw-detail" initial={{ opacity: 0, x: 16 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0, x: 16 }}>
              <Detail
                app={selectedApp}
                icon={iconFor(selectedApp)}
                policy={policyOf(selectedApp) ?? { mode: "latest" }}
                onPolicy={(p) => setPolicy(selectedApp, p)}
                onUpgrade={(v) => runUpgrade(selectedApp, v)}
                onWizard={(v) => runWizard(selectedApp, v)}
                installer={installers.find((f) => f.id === selectedApp.id)}
                onRunInstaller={runInstaller}
                onDownloaded={loadInstallers}
                phase={phases[appKey(selectedApp)]}
                onClose={() => setSelected(null)}
              />
            </motion.aside>
          )}
        </AnimatePresence>
      </div>
      )}
    </div>
  );
}

function DownloadedList({ installers, appFor, iconFor, onRun, onReveal, onCheck, scanning }: {
  installers: InstallerFile[];
  appFor: (f: InstallerFile) => SoftwareApp | undefined;
  iconFor: (a: SoftwareApp) => string | undefined;
  onRun: (f: InstallerFile) => void;
  onReveal: () => void;
  onCheck: () => void;
  scanning: boolean;
}) {
  return (
    <div className="card sw-list">
      <p className="muted small sw-installers-hint">
        Some apps can't be updated silently: their installer needs you to click through it. Run it from here, finish it in
        its window, then <button className="link" onClick={onCheck} disabled={scanning}>{scanning ? "checking…" : "check again"}</button>.
      </p>
      {installers.length === 0 ? (
        <div className="empty-state">
          <h2>No installers downloaded</h2>
          <p className="muted">Open an app in Updates and choose “Install with its own wizard” or “Download installer”.</p>
        </div>
      ) : (
        installers.map((f) => {
          const app = appFor(f);
          return (
            <div key={f.path} className="sw-row">
              <AppIcon name={app?.name ?? f.id ?? f.name} url={app ? iconFor(app) : undefined} />
              <div className="sw-main">
                <strong className="ellipsis">{app?.name ?? f.id ?? f.name}</strong>
                <span className="muted small ellipsis" title={f.path}>{f.name}</span>
              </div>
              <span className="muted small">{bytes(f.bytes)} · {agoLabel(f.modifiedMs)}</span>
              <span className="sw-action">
                <button className="btn small-btn" onClick={() => onRun(f)}>Run installer</button>
              </span>
            </div>
          );
        })
      )}
      <div className="sw-buttons sw-installers-foot">
        <button className="btn" onClick={onReveal}>Open download folder</button>
      </div>
    </div>
  );
}

function AppIcon({ name, url }: { name: string; url?: string }) {
  if (url) return <img className="sw-icon" src={url} alt="" />;
  // Initials on a colour derived from the name, like Ressac.
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  const initials = name.replace(/[^A-Za-z0-9 ]/g, "").split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join("").toUpperCase();
  return <span className="sw-icon initials" style={{ background: `hsl(${h} 55% 45%)` }}>{initials || "?"}</span>;
}

interface DetailProps {
  app: SoftwareApp;
  icon?: string;
  policy: Policy;
  onPolicy: (p: Policy) => void;
  onUpgrade: (version?: string) => Promise<boolean>;
  onWizard: (version?: string) => void;
  installer?: InstallerFile;
  onRunInstaller: (f: InstallerFile) => void;
  onDownloaded: () => void;
  phase?: Phase;
  onClose: () => void;
}

function Detail({ app, icon, policy, onPolicy, onUpgrade, onWizard, installer, onRunInstaller, onDownloaded, phase, onClose }: DetailProps) {
  const [fields, setFields] = useState<DetailField[] | null>(null);
  const [versions, setVersions] = useState<string[] | null>(null);
  const [chosen, setChosen] = useState("");
  const [task, setTask] = useState<string | null>(null);
  const major = majorOf(app.installed_version);

  useEffect(() => {
    setFields(null);
    setVersions(null);
    softwareApi.details(app).then(setFields).catch(() => setFields([]));
  }, [app]);

  const loadVersions = () => softwareApi.versions(app).then(setVersions).catch(() => setVersions([]));
  const links = (fields ?? []).filter((f) => /^https?:\/\//.test(f.value));

  const runTask = async (label: string, fn: (onLine: (l: string) => void) => Promise<unknown>) => {
    setTask(`${label}…`);
    try {
      await fn((l) => setTask(l));
      setTask(`${label}: done`);
    } catch (e) {
      setTask(String(e));
    }
  };

  return (
    <div className="sw-detail-inner">
      <div className="sw-detail-head">
        <AppIcon name={app.name} url={icon} />
        <div>
          <h2>{app.name}</h2>
          <p className="muted small">{app.publisher ?? app.id}</p>
        </div>
        <button className="icon-btn" onClick={onClose} title="Close">✕</button>
      </div>

      <dl className="facts">
        <div><dt>Installed</dt><dd>{app.installed_version ?? "Unknown"}</dd></div>
        <div><dt>Available</dt><dd>{app.available_version ?? "Up to date"}</dd></div>
        <div><dt>Managed by</dt><dd>{MANAGER_LABEL[app.manager] ?? app.manager}</dd></div>
        <div><dt>Package</dt><dd className="mono">{app.id}</dd></div>
      </dl>

      <div className="sw-section">
        <span className="footer-label">Updates for this app</span>
        <div className="segmented small">
          <button className={policy.mode === "latest" ? "on" : ""} onClick={() => onPolicy({ mode: "latest" })}>Always latest</button>
          {major && (
            <button className={policy.mode === "major" ? "on" : ""} onClick={() => onPolicy({ mode: "major", major })}>
              Stay on {policy.mode === "major" ? policy.major : major}.x
            </button>
          )}
          <button className={policy.mode === "ignore" ? "on" : ""} onClick={() => onPolicy({ mode: "ignore" })}>Ignore</button>
        </div>
        <p className="muted small">
          {policy.mode === "major"
            ? "Only updates within this major version are offered — useful for long-term-support releases."
            : policy.mode === "ignore"
              ? "Vigil won't offer or announce updates for this app."
              : "Vigil offers every new version."}
        </p>
      </div>

      {app.can_upgrade && (
        <div className="sw-section">
          {app.hasUpdate && policy.mode === "major" && majorOf(app.available_version) !== policy.major ? (
            <button
              className="btn primary wide"
              disabled={phase?.state === "running"}
              onClick={async () => {
                const list = await softwareApi.versions(app).catch(() => []);
                const target = latestOfMajor(list, policy.major, app.installed_version);
                if (target) onUpgrade(target);
                else setTask(`No newer ${policy.major}.x build is available. ${app.available_version} is a new major version.`);
              }}
            >
              Update within {policy.major}.x
            </button>
          ) : (
            app.hasUpdate &&
            policy.mode !== "ignore" && (
              <button className="btn primary wide" disabled={phase?.state === "running"} onClick={() => onUpgrade()}>
                Update to {app.available_version ?? "the latest version"}
              </button>
            )
          )}
          {phase && <p className={`small ${phase.state === "done" ? (phase.ok ? "ok-text" : "error-text") : "muted"}`}>{phase.line}</p>}
          {phase?.state === "done" && !phase.ok && app.manager === "winget" && (
            <div className="notice sw-wizard-tip">
              <p>Some installers ask for confirmation or can't run silently. Open its own setup wizard instead and click through it.</p>
              <button className="btn primary" onClick={() => onWizard(chosen || undefined)}>Install with its own wizard</button>
            </div>
          )}
          {versions === null ? (
            <button className="btn wide" onClick={loadVersions}>Choose a specific version…</button>
          ) : versions.length > 0 ? (
            <div className="sw-versions">
              <select value={chosen} onChange={(e) => setChosen(e.target.value)}>
                <option value="">Latest</option>
                {versions.map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
              <button className="btn" disabled={!chosen} onClick={() => onUpgrade(chosen)}>Install this version</button>
            </div>
          ) : (
            <p className="muted small">This package manager doesn't list older versions.</p>
          )}
          {task && <p className="muted small">{task}</p>}
        </div>
      )}

      {app.manager === "winget" && (app.hasUpdate || installer) && (
        <div className="sw-section">
          <span className="footer-label">Installer</span>
          <p className="muted small">
            For apps that can't update silently: Vigil gets the installer and opens it, and you finish it in its window.
          </p>
          {installer && (
            <button className="btn primary wide" onClick={() => onRunInstaller(installer)} title={installer.path}>
              Run the downloaded installer
              <small className="sw-installer-name">{installer.name}</small>
            </button>
          )}
          <div className="sw-buttons">
            <button className="btn" disabled={phase?.state === "running"} onClick={() => onWizard(chosen || undefined)}>Install with its own wizard</button>
            <button className="btn" onClick={() => runTask("Download", (cb) => softwareApi.download(app, chosen || undefined, cb).then(onDownloaded))}>Download only</button>
          </div>
        </div>
      )}

      <div className="sw-section">
        {fields === null ? (
          <p className="muted small">Loading details…</p>
        ) : (
          <dl className="sw-fields">
            {fields.filter((f) => !/^https?:\/\//.test(f.value)).slice(0, 12).map((f) => (
              <div key={f.label}><dt>{f.label}</dt><dd>{f.value}</dd></div>
            ))}
          </dl>
        )}
        {links.map((l) => (
          <button key={l.label} className="link small" onClick={() => softwareApi.openUrl(l.value)}>{l.label} ↗</button>
        ))}
      </div>
    </div>
  );
}
