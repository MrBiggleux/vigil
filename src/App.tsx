import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { Sidebar, type View } from "./components/Sidebar";
import { useReport } from "./hooks/useReport";
import { isDesktop, source } from "./lib/backend";
import { Apps } from "./views/Apps";
import { Insights } from "./views/Insights";
import { Learn } from "./views/Learn";
import { Memory } from "./views/Memory";
import { Overview } from "./views/Overview";

export default function App() {
  const { report, history } = useReport();
  const [view, setView] = useState<View>("overview");
  const [interval, setIntervalMs] = useState(1500);

  useEffect(() => {
    source.getInterval().then(setIntervalMs);
  }, []);

  const changeInterval = (ms: number) => source.setInterval(ms).then(setIntervalMs);
  const alertCount = report?.insights.filter((i) => i.severity !== "info").length ?? 0;

  return (
    <div className="shell">
      <Sidebar
        view={view}
        onNavigate={setView}
        alertCount={alertCount}
        interval={interval}
        onIntervalChange={changeInterval}
        live={report !== null}
        preview={!isDesktop}
      />
      <main className="content">
        {report === null ? (
          <div className="loading">
            <span className="live-dot on" /> Taking the first measurements…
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
              {view === "overview" && <Overview report={report} history={history} onNavigate={setView} />}
              {view === "apps" && <Apps report={report} />}
              {view === "memory" && <Memory report={report} />}
              {view === "insights" && <Insights report={report} />}
              {view === "learn" && <Learn />}
            </motion.div>
          </AnimatePresence>
        )}
      </main>
    </div>
  );
}
