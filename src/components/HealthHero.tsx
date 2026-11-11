import { AnimatePresence, motion } from "motion/react";
import type { Report } from "../lib/types";
import { duration } from "../lib/format";
import { useT } from "../i18n";

export function HealthHero({ report }: { report: Report }) {
  const t = useT();
  const { health, machine } = report;
  return (
    <section className={`hero status-${health.status}`}>
      {/* React tip: a new `key` remounts the element, which restarts its CSS
          animations: the orb pulses again when the status changes, then rests. */}
      <div className="orb" aria-hidden key={health.status}>
        <span className="orb-ring" />
        <span className="orb-ring delay" />
        <span className="orb-core" />
      </div>
      <div className="hero-text">
        <AnimatePresence mode="wait">
          <motion.h1
            key={health.headline}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            transition={{ duration: 0.25 }}
          >
            {health.headline}
          </motion.h1>
        </AnimatePresence>
        <p className="hero-sub">{health.subline}</p>
        <p className="hero-meta">
          {machine.hostName} · {machine.osName} · {machine.cpuBrand} · {t.overview.hero.uptime(duration(report.uptimeSecs))}
        </p>
      </div>
    </section>
  );
}
