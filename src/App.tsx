import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { AiPanel, type AiAsk } from "./components/AiPanel";
import { Sidebar, type View } from "./components/Sidebar";
import { useReport } from "./hooks/useReport";
import { ai, type AiSettingsView } from "./lib/ai";
import { SettingsDialog, type SettingsTab } from "./components/SettingsDialog";
import { getT, useT } from "./i18n";
import { isDesktop, source } from "./lib/backend";
import type { HealthStatus, Insight } from "./lib/types";
import { Apps } from "./views/Apps";
import { Insights } from "./views/Insights";
import { Learn } from "./views/Learn";
import { Memory } from "./views/Memory";
import { Overview } from "./views/Overview";
import { Storage } from "./views/Storage";
import { Activity } from "./views/Activity";
import { Services } from "./views/Services";
import { Updates } from "./views/Updates";
import { Toasts } from "./components/Toasts";
import { activity, useActivity } from "./lib/activity";
import { SystemInfo } from "./views/SystemInfo";
import { Timeline } from "./views/Timeline";
import { Weekly } from "./views/Weekly";

const SEVERITY_RANK: Record<HealthStatus, number> = { good: 0, busy: 1, strained: 2 };
const LIVE_COOLDOWN_MS = 5 * 60 * 1000;

export type RequestAi = (ask: Omit<AiAsk, "nonce">) => void;

export default function App() {
  // React tip: reading the language here re-renders the whole tree when it changes.
  const t = useT();
  const { report, history } = useReport();
  const [view, setView] = useState<View>("overview");
  /** The weekly report to open (from an Activity event); the latest otherwise. */
  const [reportId, setReportId] = useState<string | null>(null);
  const [interval, setIntervalMs] = useState(1500);
  const [aiOpen, setAiOpen] = useState(false);
  const [aiUnseen, setAiUnseen] = useState(false);
  const [ask, setAsk] = useState<AiAsk | null>(null);
  const [aiSettings, setAiSettings] = useState<AiSettingsView | null>(null);

  const [settingsTab, setSettingsTab] = useState<SettingsTab | null>(null);
  const [settingsHint, setSettingsHint] = useState<string | null>(null);

  useEffect(() => {
    source.getInterval().then(setIntervalMs);
    ai.getSettings().then(setAiSettings);
  }, []);

  const openSettings = useCallback((tab: SettingsTab = "general", hint?: string) => {
    setSettingsHint(hint ?? null);
    setSettingsTab(tab);
  }, []);
  const openAiSettings = useCallback((hint?: string) => openSettings("ai", hint), [openSettings]);

  // Ctrl+J toggles the assistant from anywhere.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === ",") {
        e.preventDefault();
        setSettingsHint(null);
        setSettingsTab((t) => (t ? null : "general"));
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "j") {
        e.preventDefault();
        setAiOpen((o) => !o);
        setAiUnseen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const requestAi: RequestAi = useCallback((a) => {
    setAiOpen(true);
    setAiUnseen(false);
    setAsk({ ...a, nonce: Date.now() });
  }, []);

  const askAboutInsight = useCallback(
    (i: Insight) =>
      requestAi({ question: getT().ai.explainInsight(i.title, i.detail) }),
    [requestAi],
  );

  // Live analysis: when health gets worse, ask the AI on its own (throttled).
  const status = report?.health.status;
  const previous = useRef<HealthStatus | undefined>(undefined);
  const lastLive = useRef(0);
  useEffect(() => {
    if (!status) return;
    const worse = previous.current !== undefined && SEVERITY_RANK[status] > SEVERITY_RANK[previous.current];
    previous.current = status;
    if (!worse || !aiSettings?.settings.liveAnalysis) return;
    if (Date.now() - lastLive.current < LIVE_COOLDOWN_MS) return;
    lastLive.current = Date.now();
    setAsk({ nonce: Date.now(), reason: getT().ai.statusChanged(report!.health.headline) });
  }, [status, aiSettings, report]);

  const changeInterval = (ms: number) => source.setInterval(ms).then(setIntervalMs);
  const alertCount = report?.insights.filter((i) => i.severity !== "info").length ?? 0;
  const { unread } = useActivity();
  const markUnseen = useCallback((answer: string) => {
    setAiUnseen(true);
    // Answers arriving while the panel is closed go to the activity journal.
    const summary = answer.replace(/[#*_`>]/g, "").replace(/\s+/g, " ").trim().slice(0, 240);
    activity.add("ai", "info", "AI analysis ready", summary + (answer.length > 240 ? "…" : ""));
  }, []);
  const openActivity = useCallback(() => setView("activity"), []);

  return (
    <div className={`shell ${aiOpen ? "with-ai" : ""}`}>
      <Sidebar
        view={view}
        onNavigate={setView}
        alertCount={alertCount}
        unreadCount={unread}
        onOpenSettings={() => openSettings()}
        settingsOpen={settingsTab !== null}
        live={report !== null}
        preview={!isDesktop}
        aiOpen={aiOpen}
        aiUnseen={aiUnseen}
        onToggleAi={() => {
          setAiOpen((o) => !o);
          setAiUnseen(false);
        }}
      />
      <main className="content">
        {report === null ? (
          <div className="loading">
            <span className="live-dot on" /> {t.common.firstMeasurements}
          </div>
        ) : (
          <AnimatePresence mode="wait">
            <motion.div
              key={view}
              initial={{ opacity: 0, y: 10 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.2, ease: "easeOut" }}
            >
              {view === "overview" && (
                <Overview
                  report={report}
                  history={history}
                  onNavigate={setView}
                  onAskAi={requestAi}
                  onAskInsight={askAboutInsight}
                />
              )}
              {view === "apps" && <Apps report={report} history={history} onAskAi={requestAi} />}
              {view === "memory" && <Memory report={report} />}
              {view === "storage" && <Storage />}
              {view === "updates" && <Updates onAskAi={requestAi} onOpenSettings={openSettings} />}
              {view === "services" && <Services onAskAi={requestAi} />}
              {view === "system" && <SystemInfo onAskAi={requestAi} />}
              {view === "insights" && <Insights report={report} onAskInsight={askAboutInsight} />}
              {view === "activity" && (
                <Activity
                  onOpenReport={(id) => {
                    setReportId(id);
                    setView("weekly");
                  }}
                />
              )}
              {view === "timeline" && <Timeline onAskAi={requestAi} />}
              {view === "weekly" && <Weekly onNavigate={setView} onAskAi={requestAi} openId={reportId} />}
              {view === "learn" && <Learn />}
            </motion.div>
          </AnimatePresence>
        )}
      </main>
      <SettingsDialog
        open={settingsTab !== null}
        tab={settingsTab ?? "general"}
        onTab={(t) => {
          setSettingsTab(t);
          setSettingsHint(null);
        }}
        onClose={() => setSettingsTab(null)}
        hint={settingsHint}
        interval={interval}
        onIntervalChange={changeInterval}
        aiSettings={aiSettings}
        onAiSettingsChange={setAiSettings}
      />
      <Toasts onOpen={openActivity} suppressed={view === "activity"} />
      <AiPanel
        open={aiOpen}
        onClose={() => setAiOpen(false)}
        report={report}
        history={history}
        view={view}
        ask={ask}
        settings={aiSettings}
        onOpenSettings={openAiSettings}
        onAnswerWhileClosed={markUnseen}
      />
    </div>
  );
}
