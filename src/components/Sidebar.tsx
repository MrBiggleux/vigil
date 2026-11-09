import { motion } from "motion/react";
import type { ComponentType, SVGProps } from "react";
import { AppsIcon, BellIcon, ChipIcon, GearIcon, UpdateIcon, DiskIcon, InsightIcon, LearnIcon, MemoryIcon, OverviewIcon, SparkleIcon } from "./Icons";

export type View = "overview" | "apps" | "memory" | "storage" | "updates" | "services" | "system" | "insights" | "activity" | "learn";

const NAV: { id: View; label: string; icon: ComponentType<SVGProps<SVGSVGElement>> }[] = [
  { id: "overview", label: "Overview", icon: OverviewIcon },
  { id: "apps", label: "Apps", icon: AppsIcon },
  { id: "memory", label: "Memory", icon: MemoryIcon },
  { id: "storage", label: "Storage", icon: DiskIcon },
  { id: "updates", label: "Updates", icon: UpdateIcon },
  { id: "services", label: "Services", icon: GearIcon },
  { id: "system", label: "System info", icon: ChipIcon },
  { id: "insights", label: "Insights", icon: InsightIcon },
  { id: "activity", label: "Activity", icon: BellIcon },
  { id: "learn", label: "Learn", icon: LearnIcon },
];

const INTERVALS = [1000, 1500, 3000, 5000];

interface SidebarProps {
  view: View;
  onNavigate: (view: View) => void;
  alertCount: number;
  unreadCount: number;
  interval: number;
  onIntervalChange: (ms: number) => void;
  live: boolean;
  preview: boolean;
  aiOpen: boolean;
  aiUnseen: boolean;
  onToggleAi: () => void;
}

export function Sidebar({ view, onNavigate, alertCount, unreadCount, interval, onIntervalChange, live, preview, aiOpen, aiUnseen, onToggleAi }: SidebarProps) {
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
        {NAV.map(({ id, label, icon: Icon }) => (
          <button key={id} className={`nav-item ${view === id ? "active" : ""}`} onClick={() => onNavigate(id)}>
            {view === id && (
              // Shared layoutId: motion slides this highlight between items.
              <motion.span layoutId="nav-highlight" className="nav-highlight" transition={{ type: "spring", stiffness: 500, damping: 38 }} />
            )}
            <Icon />
            <span>{label}</span>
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
        <span>Ask AI</span>
        {aiUnseen && <span className="ai-unseen" />}
        <kbd>Ctrl J</kbd>
      </button>

      <div className="sidebar-footer">
        <div className="footer-label">Refresh every</div>
        <div className="segmented small">
          {INTERVALS.map((ms) => (
            <button key={ms} className={interval === ms ? "on" : ""} onClick={() => onIntervalChange(ms)}>
              {ms / 1000}s
            </button>
          ))}
        </div>
        <div className="live">
          <span className={`live-dot ${live ? "on" : ""}`} />
          {preview ? "Preview data" : live ? "Watching live" : "Connecting…"}
        </div>
        <p className="footer-hint">Closing the window keeps Vigil watching from the tray.</p>
      </div>
    </aside>
  );
}
