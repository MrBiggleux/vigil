import { motion } from "motion/react";
import type { ComponentType, SVGProps } from "react";
import { useT } from "../i18n";
import { SettingsIcon, AppsIcon, BellIcon, ChipIcon, GearIcon, UpdateIcon, DiskIcon, InsightIcon, LearnIcon, MemoryIcon, OverviewIcon, ReportIcon, SparkleIcon, TimelineIcon } from "./Icons";

export type View = "overview" | "apps" | "memory" | "storage" | "updates" | "services" | "system" | "crashes" | "insights" | "activity" | "timeline" | "weekly" | "learn";

const NAV: { id: View; icon: ComponentType<SVGProps<SVGSVGElement>> }[] = [
  { id: "overview", icon: OverviewIcon },
  { id: "apps", icon: AppsIcon },
  { id: "memory", icon: MemoryIcon },
  { id: "storage", icon: DiskIcon },
  { id: "updates", icon: UpdateIcon },
  { id: "services", icon: GearIcon },
  { id: "system", icon: ChipIcon },
  { id: "insights", icon: InsightIcon },
  { id: "activity", icon: BellIcon },
  { id: "timeline", icon: TimelineIcon },
  { id: "weekly", icon: ReportIcon },
  { id: "learn", icon: LearnIcon },
];

interface SidebarProps {
  view: View;
  onNavigate: (view: View) => void;
  alertCount: number;
  unreadCount: number;
  onOpenSettings: () => void;
  settingsOpen: boolean;
  live: boolean;
  preview: boolean;
  aiOpen: boolean;
  aiUnseen: boolean;
  onToggleAi: () => void;
}

export function Sidebar({ view, onNavigate, alertCount, unreadCount, onOpenSettings, settingsOpen, live, preview, aiOpen, aiUnseen, onToggleAi }: SidebarProps) {
  const t = useT().common;
  return (
    <aside className="sidebar">
      <div className="brand">
        <svg viewBox="0 0 24 24" width="22" height="22" className="brand-mark">
          <path d="M3 12.5h3.6l1.6-4.2 2.6 8 1.8-5.4 1 1.6H21" fill="none" stroke="url(#brand)" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
          <defs>
            <linearGradient id="brand" x1="0" x2="1">
              <stop offset="0" stopColor="var(--accent)" />
              <stop offset="1" stopColor="var(--accent-2)" />
            </linearGradient>
          </defs>
        </svg>
        <span>Vigil</span>
      </div>

      <nav>
        {NAV.map(({ id, icon: Icon }) => (
          <button key={id} className={`nav-item ${view === id ? "active" : ""}`} onClick={() => onNavigate(id)}>
            {view === id && (
              // Shared layoutId: motion slides this highlight between items.
              <motion.span layoutId="nav-highlight" className="nav-highlight" transition={{ type: "spring", stiffness: 500, damping: 38 }} />
            )}
            <Icon />
            <span>{t.nav[id]}</span>
            {id === "insights" && alertCount > 0 && <span className="nav-badge">{alertCount}</span>}
            {id === "activity" && unreadCount > 0 && (
              <motion.span key={unreadCount} className="nav-badge accent" initial={{ scale: 0.6 }} animate={{ scale: 1 }}>
                {unreadCount}
              </motion.span>
            )}
          </button>
        ))}
      </nav>

      <button className={`ai-launch ${aiOpen ? "on" : ""}`} onClick={onToggleAi} title="Ctrl+J">
        <SparkleIcon />
        <span>{t.askAi}</span>
        {aiUnseen && <span className="ai-unseen" />}
        <kbd>Ctrl J</kbd>
      </button>

      <div className="sidebar-footer">
        <button className={`nav-item settings-launch ${settingsOpen ? "active" : ""}`} onClick={onOpenSettings} title={t.settingsShortcut}>
          <SettingsIcon />
          <span>{t.settings}</span>
          <kbd>Ctrl ,</kbd>
        </button>
        <div className="live">
          <span className={`live-dot ${live ? "on" : ""}`} />
          {preview ? t.previewData : live ? t.watchingLive : t.connecting}
        </div>
      </div>
    </aside>
  );
}
