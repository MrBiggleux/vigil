import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState, type ComponentType, type SVGProps } from "react";
import type { AiSettingsView } from "../lib/ai";
import { isDesktop } from "../lib/backend";
import { softwareApi } from "../lib/software";
import { AiSettingsForm } from "./AiSettingsForm";
import { SettingsIcon, SlidersIcon, SparkleIcon, UpdateIcon } from "./Icons";
import { Modal } from "./Modal";
import { setIdentitySettings, useIdentitySettings } from "../lib/identity";
import { num } from "../lib/format";
import { i18n, LANGUAGES, systemLocale, useT, usePreference, type Preference } from "../i18n";
import { Select, type SelectOption } from "./Select";
import { LiveControl } from "./MemoryOptimizer";
import { UpdateSettings } from "./UpdateSettings";
import { weekdayName, weeklyApi, type WeeklySettings } from "../lib/weekly";

export type SettingsTab = "general" | "ai" | "updates";

const TABS: { id: SettingsTab; icon: ComponentType<SVGProps<SVGSVGElement>> }[] = [
  { id: "general", icon: SlidersIcon },
  { id: "ai", icon: SparkleIcon },
  { id: "updates", icon: UpdateIcon },
];

const INTERVALS = [1000, 1500, 3000, 5000];

interface Props {
  open: boolean;
  tab: SettingsTab;
  onTab: (tab: SettingsTab) => void;
  onClose: () => void;
  /** Why the dialog was opened (e.g. the assistant needs a model first). */
  hint?: string | null;
  interval: number;
  onIntervalChange: (ms: number) => void;
  aiSettings: AiSettingsView | null;
  onAiSettingsChange: (view: AiSettingsView) => void;
}

/** Every setting in one place, opened from the sidebar (or Ctrl+,). */
export function SettingsDialog({ open, tab, onTab, onClose, hint, interval, onIntervalChange, aiSettings, onAiSettingsChange }: Props) {
  const t = useT().common;
  const s = t.settingsDialog;
  return (
    <Modal open={open} onClose={onClose} title={t.settings} icon={<SettingsIcon />} width={820} height={580} className="settings-dialog" resizable="settings">
      <div className="settings-layout">
        <nav className="settings-nav">
          {TABS.map(({ id, icon: Icon }) => (
            <button key={id} className={`settings-nav-item ${tab === id ? "active" : ""}`} onClick={() => onTab(id)}>
              {/* React tip: one shared layoutId makes motion slide the same pill between buttons. */}
              {tab === id && <motion.span layoutId="settings-pill" className="settings-pill" transition={{ type: "spring", stiffness: 500, damping: 38 }} />}
              <Icon width={16} height={16} />
              <span>{s.tabs[id]}</span>
            </button>
          ))}
        </nav>
        <div className="settings-content">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div key={tab} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }} transition={{ duration: 0.14 }}>
              {tab === "general" && <General interval={interval} onIntervalChange={onIntervalChange} />}
              {tab === "ai" &&
                (aiSettings ? (
                  <section className="settings-section">
                    <h3>{s.aiTitle}</h3>
                    <p className="muted small">{s.aiHint}</p>
                    {hint && <p className="notice setup-hint">{hint}</p>}
                    <AiSettingsForm view={aiSettings} onChange={onAiSettingsChange} />
                  </section>
                ) : (
                  <p className="muted small">{t.loading}</p>
                ))}
              {tab === "updates" && (
                <section className="settings-section">
                  <h3>{s.updatesTitle}</h3>
                  <p className="muted small">{s.updatesHint}</p>
                  <UpdateSettings />
                </section>
              )}
            </motion.div>
          </AnimatePresence>
        </div>
      </div>
    </Modal>
  );
}

function General({ interval, onIntervalChange }: { interval: number; onIntervalChange: (ms: number) => void }) {
  const t = useT().common;
  const s = t.settingsDialog;
  const preference = usePreference();
  const liveTitle = useT().optimizer.live.title;
  const [autostart, setAutostart] = useState<boolean | null>(null);
  useEffect(() => {
    softwareApi.autostart().then(setAutostart).catch(() => setAutostart(false));
  }, []);
  const system = navigator.userAgent.includes("Mac") ? "macOS" : navigator.userAgent.includes("Linux") ? "Linux" : "Windows";
  const systemName = LANGUAGES.find((l) => l.id === systemLocale())?.name ?? "English";
  const choices: SelectOption<Preference>[] = [
    { value: "system", label: s.languageSystem(systemName) },
    ...LANGUAGES.map((l) => ({ value: l.id, label: l.name })),
  ];

  return (
    <section className="settings-section">
      <h3>{s.language}</h3>
      <div className="setting-row">
        <small className="muted">{s.languageHint}</small>
        <Select label={s.language} value={preference} options={choices} onChange={(p) => i18n.setPreference(p)} />
      </div>

      <h3>{s.startup}</h3>
      <label className="toggle">
        <input
          type="checkbox"
          checked={!!autostart}
          disabled={autostart === null}
          onChange={(e) => {
            const on = e.target.checked;
            softwareApi.setAutostart(on).then(() => setAutostart(on));
          }}
        />
        <span className="toggle-track" />
        <div>
          <strong>{s.startWith(system)}</strong>
          <small>{s.startWithHint}{!isDesktop && s.previewNotSaved}</small>
        </div>
      </label>

      <h3>{s.live}</h3>
      <div className="setting-row">
        <div>
          <strong>{s.refreshEvery}</strong>
          <small>{s.refreshHint}</small>
        </div>
        <div className="segmented small">
          {INTERVALS.map((ms) => (
            <button key={ms} className={interval === ms ? "on" : ""} onClick={() => onIntervalChange(ms)}>
              {num(ms / 1000, ms % 1000 ? 1 : 0)}{"\u202f"}s
            </button>
          ))}
        </div>
      </div>

      <WeeklySetting />

      <IdentitySetting />

      <h3>{liveTitle}</h3>
      <LiveControl compact />

      <h3>{s.window}</h3>
      <p className="muted small">{s.windowHint}</p>
    </section>
  );
}

/** Online descriptions of unknown apps (off by default). */
function IdentitySetting() {
  const t = useT().identity.settings;
  const s = useIdentitySettings();
  return (
    <>
      <h3>{t.title}</h3>
      <label className="toggle">
        <input type="checkbox" checked={s.onlineAuto} onChange={(e) => setIdentitySettings({ ...s, onlineAuto: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>{t.toggle}</strong>
          <small>{t.hint}</small>
        </div>
      </label>
    </>
  );
}

/** Weekly report: on/off and the day it is made. */
function WeeklySetting() {
  const w = useT().weekly.settings;
  const [v, setV] = useState<WeeklySettings | null>(null);
  useEffect(() => {
    weeklyApi.settings().then(setV);
  }, []);
  if (!v) return null;
  const save = (next: WeeklySettings) => {
    setV(next);
    weeklyApi.setSettings(next);
  };
  const days: SelectOption<string>[] = [0, 1, 2, 3, 4, 5, 6].map((d) => ({ value: String(d), label: weekdayName(d) }));
  return (
    <>
      <h3>{w.title}</h3>
      <label className="toggle">
        <input type="checkbox" checked={v.enabled} onChange={(e) => save({ ...v, enabled: e.target.checked })} />
        <span className="toggle-track" />
        <div>
          <strong>{w.toggle}</strong>
          <small>{w.hint}</small>
        </div>
      </label>
      <div className="setting-row" style={v.enabled ? undefined : { opacity: 0.5, pointerEvents: "none" }}>
        <strong>{w.day}</strong>
        <Select label={w.day} value={String(v.day)} options={days} onChange={(d) => save({ ...v, day: Number(d) })} />
      </div>
    </>
  );
}
