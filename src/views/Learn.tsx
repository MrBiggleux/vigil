import { AnimatePresence, motion } from "motion/react";
import { useMemo, useState } from "react";
import { glossary, type GlossaryId } from "../lib/glossary";
import { useT } from "../i18n";

export function Learn() {
  const t = useT();
  const l = t.insights.learn;
  // React tip: rebuilt only when the language changes (t is a new object then).
  const entries = useMemo(() => glossary(t), [t]);
  const [open, setOpen] = useState<GlossaryId | null>("cpu");
  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>{l.title}</h1>
          <p className="muted">{l.intro}</p>
        </div>
      </header>
      <div className="glossary">
        {entries.map((g) => {
          const isOpen = open === g.id;
          return (
            <motion.article layout key={g.id} className={`card gloss ${isOpen ? "open" : ""}`} transition={{ duration: 0.2 }}>
              <button className="gloss-head" onClick={() => setOpen(isOpen ? null : g.id)}>
                <div>
                  <h2>{g.term}</h2>
                  <p className="muted">{g.short}</p>
                </div>
                <span className="gloss-toggle">{isOpen ? "−" : "+"}</span>
              </button>
              <AnimatePresence initial={false}>
                {isOpen && (
                  <motion.div
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.22 }}
                    className="gloss-body"
                  >
                    {g.body.map((p) => (
                      <p key={p}>{p}</p>
                    ))}
                    <p className="gloss-meta">
                      <span>{l.aka}</span> {g.aka}
                    </p>
                    <p className="gloss-meta">
                      <span>{l.seenIn}</span> {g.seenIn}
                    </p>
                  </motion.div>
                )}
              </AnimatePresence>
            </motion.article>
          );
        })}
      </div>
    </div>
  );
}
