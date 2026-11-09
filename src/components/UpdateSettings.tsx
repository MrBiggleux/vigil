// Updates settings (background checks, sources, downloaded installers), shown in the Settings dialog.
import { useEffect, useState } from "react";
import { useT } from "../i18n";
import { bytes } from "../lib/format";
import { MANAGER_LABEL, softwareApi, type BackgroundCheck, type SoftwareView } from "../lib/software";
import { publishSoftwareSettings } from "../lib/softwareStore";

export function UpdateSettings() {
  const t = useT();
  const [view, setView] = useState<SoftwareView | null>(null);
  useEffect(() => {
    softwareApi.state().then(setView);
  }, []);
  if (!view) return <p className="muted small">{t.common.loading}</p>;
  const onChange = (v: SoftwareView) => {
    setView(v);
    publishSoftwareSettings(v.settings);
  };
  return <UpdateSettingsForm view={view} onChange={onChange} />;
}

function UpdateSettingsForm({ view, onChange }: { view: SoftwareView; onChange: (v: SoftwareView) => void }) {
  const t = useT().updates.settingsPanel;
  const [stats, setStats] = useState<{ path: string; files: number; bytes: number } | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  useEffect(() => {
    softwareApi.downloadStats().then(setStats);
  }, []);
  const bg = view.settings.background;
  const setBg = (patch: Partial<BackgroundCheck>) => {
    const background = { ...bg, ...patch };
    onChange({ ...view, settings: { ...view.settings, background } });
    softwareApi.setBackground(background);
  };
  const toggleSource = (id: string, on: boolean) => {
    const sources = { ...view.settings.sources, [id]: on };
    onChange({ ...view, settings: { ...view.settings, sources } });
    softwareApi.setSources(sources);
  };
  const intervals = [60, 180, 360, 720, 1440];

  return (
    <section className="settings-grid">
      <div>
        <h2>{t.background}</h2>
        <label className="toggle">
          <input type="checkbox" checked={bg.enabled} onChange={(e) => setBg({ enabled: e.target.checked })} />
          <span className="toggle-track" />
          <div><strong>{t.checkInBackground}</strong><small>{t.checkInBackgroundHint}</small></div>
        </label>
        <div className="segmented small">
          {intervals.map((m) => (
            <button key={m} className={bg.intervalMinutes === m ? "on" : ""} onClick={() => setBg({ intervalMinutes: m })} disabled={!bg.enabled}>
              {m < 60 ? t.minutes(m) : t.hours(m / 60)}
            </button>
          ))}
        </div>
        <label className="toggle">
          <input type="checkbox" checked={bg.notify} onChange={(e) => setBg({ notify: e.target.checked })} />
          <span className="toggle-track" />
          <div><strong>{t.notify}</strong><small>{t.notifyHint}</small></div>
        </label>
      </div>
      <div>
        <h2>{t.sources}</h2>
        {view.sources.map((s) => (
          <label key={s.id} className="toggle">
            <input type="checkbox" checked={s.available && view.settings.sources[s.id] !== false} disabled={!s.available} onChange={(e) => toggleSource(s.id, e.target.checked)} />
            <span className="toggle-track" />
            <div>
              <strong>{MANAGER_LABEL[s.id] ?? s.id}</strong>
              <small>{s.available ? t.installedHere : `${t.notInstalled}${s.id === "choco" ? " — chocolatey.org" : ""}`}</small>
            </div>
          </label>
        ))}
      </div>
      <div>
        <h2>{t.downloadedInstallers}</h2>
        <p className="muted small mono">{stats?.path ?? view.downloadDir}</p>
        {stats && <p className="small">{t.filesAndSize(stats.files, bytes(stats.bytes))}</p>}
        <div className="sw-buttons">
          <button className="btn" onClick={() => softwareApi.openDownloads()}>{t.openFolder}</button>
          <button
            className="btn"
            disabled={!stats || stats.files === 0}
            onClick={() =>
              softwareApi
                .cleanDownloads()
                .then((freed) => {
                  setMessage(t.freed(bytes(freed)));
                  return softwareApi.downloadStats().then(setStats);
                })
                .catch((e) => setMessage(String(e)))
            }
          >
            {t.emptyIt}
          </button>
        </div>
        {message && <p className="small muted">{message}</p>}
      </div>
    </section>
  );
}
