import { AnimatePresence, motion } from "motion/react";
import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import type { RequestAi } from "../App";
import { SearchIcon, SparkleIcon } from "../components/Icons";
import { useT, getT } from "../i18n";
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
type Phase = { state: "running"; line: string } | { state: "done"; ok: boolean; line: string; wizard?: boolean };

export function Updates({ onAskAi, onOpenSettings }: { onAskAi: RequestAi; onOpenSettings: (tab: SettingsTab) => void }) {
  const t = useT().updates;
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
    setPhases((p) => ({ ...p, [key]: { state: "running", line: getT().updates.starting } }));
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
    setPhases((p) => ({ ...p, [key]: { state: "done", ok, line: ok ? getT().updates.updated : last || getT().updates.failed } }));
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
    setPhases((p) => ({ ...p, [key]: { state: "running", line: getT().updates.gettingInstaller } }));
    try {
      await softwareApi.installInteractive(a, version, (line) => setPhases((p) => ({ ...p, [key]: { state: "running", line } })));
      setPhases((p) => ({ ...p, [key]: { state: "done", ok: true, wizard: true, line: getT().updates.installerOpened } }));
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
          <h1>{t.title}</h1>
          <p className="muted">
            {view?.scan
              ? t.summary(offered.length, apps.length, agoLabel(view.scan.refreshedMs))
              : t.checkingInstalled}
          </p>
        </div>
        <div className="head-actions">
          <button className="btn ai-cta" onClick={() => onAskAi({})}>
            <SparkleIcon width={15} height={15} /> {t.askAi}
          </button>
          <button className="btn" onClick={() => onOpenSettings("updates")} title={t.settingsTip}>{t.settings}</button>
          <button className="btn" onClick={scan} disabled={scanning || !!updateAll}>{scanning ? t.checking : t.checkNow}</button>
          <button className="btn primary" onClick={runUpdateAll} disabled={!!updateAll || offered.length === 0}>
            {updateAll ? t.updatingProgress(updateAll.done + 1, updateAll.total) : t.updateAll(offered.length)}
          </button>
        </div>
      </header>

      {updateAll && (
        <div className="card update-all">
          <span>{t.updatingApp} <strong>{updateAll.current}</strong></span>
          <div className="volume-bar"><span style={{ width: `${(updateAll.done / updateAll.total) * 100}%` }} /></div>
        </div>
      )}
      {error && <p className="notice error">{error}</p>}
      {view?.scan?.errors.map((e) => (
        <p key={e.manager} className="notice">{e.manager !== "*" && <strong>{MANAGER_LABEL[e.manager] ?? e.manager}: </strong>}{e.message}</p>
      ))}

      <div className="toolbar">
        <div className="segmented">
          <button className={tab === "updates" ? "on" : ""} onClick={() => setTab("updates")}>{t.tabs.updates(offered.length)}</button>
          <button className={tab === "all" ? "on" : ""} onClick={() => setTab("all")}>{t.tabs.all(apps.length)}</button>
          <button className={tab === "held" ? "on" : ""} onClick={() => setTab("held")}>{t.tabs.held(held.length)}</button>
          <button className={tab === "downloaded" ? "on" : ""} onClick={() => { setTab("downloaded"); loadInstallers(); }} title={t.tabs.downloadedTip}>
            {t.tabs.downloaded(installers.length)}
          </button>
        </div>
        <label className="search">
          <SearchIcon />
          <input placeholder={t.search} value={query} onChange={(e) => setQuery(e.target.value)} />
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
          {scanning && apps.length === 0 && <p className="empty">{t.asking}</p>}
          {!scanning && shown.length === 0 && (
            <div className="empty-state">
              <h2>{tab === "updates" ? t.upToDate : t.nothingHere}</h2>
              {tab === "updates" && <p className="muted">{t.upToDateHint}</p>}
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
                    {a.alsoIn.length > 0 && t.alsoIn(a.alsoIn.map((m) => MANAGER_LABEL[m] ?? m).join(", "))}
                  </span>
                </div>
                {policy?.mode === "major" && <span className="risk risk-ondemand">{t.staysOn(policy.major)}</span>}
                {policy?.mode === "ignore" && <span className="risk risk-careful">{t.ignored}</span>}
                <span className="sw-version">
                  {a.installed_version ?? "?"}
                  {a.hasUpdate && a.available_version && <span className="sw-arrow"> → <strong>{a.available_version}</strong></span>}
                </span>
                <span className="sw-action" onClick={(e) => e.stopPropagation()}>
                  {phase?.state === "running" ? (
                    <span className="sw-progress ellipsis" title={phase.line}><span className="scan-spinner tiny" /> {phase.line}</span>
                  ) : phase?.state === "done" ? (
                    phase.ok ? (
                      <span className="ok-text">✓ {phase.wizard ? t.wizardOpened : t.updated}</span>
                    ) : (
                      <span className="sw-failed">
                        <span className="error-text" title={phase.line}>{t.failed}</span>
                        {a.manager === "winget" && (
                          <button className="btn small-btn" title={t.useWizardTip} onClick={() => runWizard(a)}>
                            {t.useWizard}
                          </button>
                        )}
                      </span>
                    )
                  ) : wantsUpdate(a, policy) && a.can_upgrade ? (
                    <button className="btn small-btn" disabled={!!updateAll} onClick={() => runUpgrade(a)}>{t.update}</button>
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
  const t = useT().updates;
  return (
    <div className="card sw-list">
      <p className="muted small sw-installers-hint">
        {t.downloadedHintBefore}
        <button className="link" onClick={onCheck} disabled={scanning}>{scanning ? t.checkingLower : t.checkAgain}</button>
        {t.downloadedHintAfter}
      </p>
      {installers.length === 0 ? (
        <div className="empty-state">
          <h2>{t.noInstallers}</h2>
          <p className="muted">{t.noInstallersHint}</p>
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
                <button className="btn small-btn" onClick={() => onRun(f)}>{t.runInstaller}</button>
              </span>
            </div>
          );
        })
      )}
      <div className="sw-buttons sw-installers-foot">
        <button className="btn" onClick={onReveal}>{t.openDownloadFolder}</button>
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
  const t = useT().updates.detail;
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

  const runTask = async (running: string, done: string, fn: (onLine: (l: string) => void) => Promise<unknown>) => {
    setTask(running);
    try {
      await fn((l) => setTask(l));
      setTask(done);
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
        <button className="icon-btn" onClick={onClose} title={t.close}>✕</button>
      </div>

      <dl className="facts">
        <div><dt>{t.installed}</dt><dd>{app.installed_version ?? t.unknown}</dd></div>
        <div><dt>{t.available}</dt><dd>{app.available_version ?? t.upToDate}</dd></div>
        <div><dt>{t.managedBy}</dt><dd>{MANAGER_LABEL[app.manager] ?? app.manager}</dd></div>
        <div><dt>{t.package}</dt><dd className="mono">{app.id}</dd></div>
      </dl>

      <div className="sw-section">
        <span className="footer-label">{t.rule}</span>
        <div className="segmented small">
          <button className={policy.mode === "latest" ? "on" : ""} onClick={() => onPolicy({ mode: "latest" })}>{t.alwaysLatest}</button>
          {major && (
            <button className={policy.mode === "major" ? "on" : ""} onClick={() => onPolicy({ mode: "major", major })}>
              {t.stayOn(policy.mode === "major" ? policy.major : major)}
            </button>
          )}
          <button className={policy.mode === "ignore" ? "on" : ""} onClick={() => onPolicy({ mode: "ignore" })}>{t.ignore}</button>
        </div>
        <p className="muted small">
          {policy.mode === "major"
            ? t.ruleMajor
            : policy.mode === "ignore"
              ? t.ruleIgnore
              : t.ruleLatest}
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
                else setTask(t.noNewerInMajor(policy.major, app.available_version ?? ""));
              }}
            >
              {t.updateWithin(policy.major)}
            </button>
          ) : (
            app.hasUpdate &&
            policy.mode !== "ignore" && (
              <button className="btn primary wide" disabled={phase?.state === "running"} onClick={() => onUpgrade()}>
                {t.updateTo(app.available_version)}
              </button>
            )
          )}
          {phase && <p className={`small ${phase.state === "done" ? (phase.ok ? "ok-text" : "error-text") : "muted"}`}>{phase.line}</p>}
          {phase?.state === "done" && !phase.ok && app.manager === "winget" && (
            <div className="notice sw-wizard-tip">
              <p>{t.wizardTip}</p>
              <button className="btn primary" onClick={() => onWizard(chosen || undefined)}>{t.installWithWizard}</button>
            </div>
          )}
          {versions === null ? (
            <button className="btn wide" onClick={loadVersions}>{t.chooseVersion}</button>
          ) : versions.length > 0 ? (
            <div className="sw-versions">
              <select value={chosen} onChange={(e) => setChosen(e.target.value)}>
                <option value="">{t.latest}</option>
                {versions.map((v) => <option key={v} value={v}>{v}</option>)}
              </select>
              <button className="btn" disabled={!chosen} onClick={() => onUpgrade(chosen)}>{t.installVersion}</button>
            </div>
          ) : (
            <p className="muted small">{t.noOlderVersions}</p>
          )}
          {task && <p className="muted small">{task}</p>}
        </div>
      )}

      {app.manager === "winget" && (app.hasUpdate || installer) && (
        <div className="sw-section">
          <span className="footer-label">{t.installer}</span>
          <p className="muted small">{t.installerHint}</p>
          {installer && (
            <button className="btn primary wide" onClick={() => onRunInstaller(installer)} title={installer.path}>
              {t.runDownloaded}
              <small className="sw-installer-name">{installer.name}</small>
            </button>
          )}
          <div className="sw-buttons">
            <button className="btn" disabled={phase?.state === "running"} onClick={() => onWizard(chosen || undefined)}>{t.installWithWizard}</button>
            <button className="btn" onClick={() => runTask(t.downloading, t.downloaded, (cb) => softwareApi.download(app, chosen || undefined, cb).then(onDownloaded))}>
              {t.downloadOnly}
            </button>
          </div>
        </div>
      )}

      <div className="sw-section">
        {fields === null ? (
          <p className="muted small">{t.loadingDetails}</p>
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
