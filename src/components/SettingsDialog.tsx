import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState, type ComponentType, type SVGProps } from "react";
import type { AiSettingsView } from "../lib/ai";
import { isDesktop } from "../lib/backend";
import { softwareApi } from "../lib/software";
import { AiSettingsForm } from "./AiSettingsForm";
import { SettingsIcon, SlidersIcon, SparkleIcon, UpdateIcon } from "./Icons";
import { Modal } from "./Modal";
import { UpdateSettings } from "./UpdateSettings";

export type SettingsTab = "general" | "ai" | "updates";

const TABS: { id: SettingsTab; label: string; icon: ComponentType<SVGProps<SVGSVGElement>> }[] = [
  { id: "general", label: "General", icon: SlidersIcon },
  { id: "ai", label: "AI assistant", icon: SparkleIcon },
  { id: "updates", label: "Updates", icon: UpdateIcon },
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
  return (
    <Modal open={open} onClose={onClose} title="Settings" icon={<SettingsIcon />} width={820} height={580} className="settings-dialog" resizable="settings">
      <div className="settings-layout">
        <nav className="settings-nav">
          {TABS.map(({ id, label, icon: Icon }) => (
            <button key={id} className={`settings-nav-item ${tab === id ? "active" : ""}`} onClick={() => onTab(id)}>
              {/* React tip: one shared layoutId makes motion slide the same pill between buttons. */}
              {tab === id && <motion.span layoutId="settings-pill" className="settings-pill" transition={{ type: "spring", stiffness: 500, damping: 38 }} />}
              <Icon width={16} height={16} />
              <span>{label}</span>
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
                    <h3>AI assistant</h3>
                    <p className="muted small">The provider that explains what Vigil sees. Ask it with Ctrl+J from anywhere.</p>
                    {hint && <p className="notice setup-hint">{hint}</p>}
                    <AiSettingsForm view={aiSettings} onChange={onAiSettingsChange} />
                  </section>
                ) : (
                  <p className="muted small">Loading…</p>
                ))}
              {tab === "updates" && (
                <section className="settings-section">
                  <h3>Updates</h3>
                  <p className="muted small">How Vigil checks your installed apps for new versions.</p>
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
  const [autostart, setAutostart] = useState<boolean | null>(null);
  useEffect(() => {
    softwareApi.autostart().then(setAutostart).catch(() => setAutostart(false));
  }, []);
  const system = navigator.userAgent.includes("Mac") ? "macOS" : navigator.userAgent.includes("Linux") ? "Linux" : "Windows";

  return (
    <section className="settings-section">
      <h3>Startup</h3>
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
          <strong>Start Vigil with {system}</strong>
          <small>Quietly, in the tray, so background checks and notifications keep working.{!isDesktop && " (Preview: not saved.)"}</small>
        </div>
      </label>

      <h3>Live measurements</h3>
      <div className="setting-row">
        <div>
          <strong>Refresh every</strong>
          <small>Shorter is more responsive; longer uses a little less CPU.</small>
        </div>
        <div className="segmented small">
          {INTERVALS.map((ms) => (
            <button key={ms} className={interval === ms ? "on" : ""} onClick={() => onIntervalChange(ms)}>
              {ms / 1000}s
            </button>
          ))}
        </div>
      </div>

      <h3>Window</h3>
      <p className="muted small">Closing the window keeps Vigil watching from the tray. Quit it from the tray icon's menu.</p>
    </section>
  );
}
