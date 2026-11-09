import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { GLOSSARY } from "../lib/glossary";

export function Learn() {
  const [open, setOpen] = useState<string | null>(GLOSSARY[0].id);
  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Learn</h1>
          <p className="muted">
            The words Task Manager, Process Explorer and RAMMap use — explained without jargon.
          </p>
        </div>
      </header>
      <div className="glossary">
        {GLOSSARY.map((g) => {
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
                      <span>Also called</span> {g.aka}
                    </p>
                    <p className="gloss-meta">
                      <span>Where to find it</span> {g.seenIn}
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
