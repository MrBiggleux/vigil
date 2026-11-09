import { AnimatePresence, motion } from "motion/react";
import { useCallback, useEffect, useState } from "react";
import { bytes } from "../lib/format";
import { storage, type CleanupEstimate, type CleanupResult, type CleanupTarget } from "../lib/storage";

type Phase = "ready" | "confirm" | "cleaning" | "done";

export function Cleanup() {
  const [targets, setTargets] = useState<CleanupTarget[]>([]);
  const [estimates, setEstimates] = useState<Record<string, CleanupEstimate | undefined>>({});
  const [selected, setSelected] = useState<Set<string>>(new Set(["user-temp", "aspnet-temp"]));
  const [phase, setPhase] = useState<Phase>("ready");
  const [results, setResults] = useState<Record<string, CleanupResult>>({});

  const measure = useCallback((list: CleanupTarget[]) => {
    setEstimates({});
    list.forEach((t) =>
      storage.cleanupEstimate(t.id).then((e) => setEstimates((prev) => ({ ...prev, [t.id]: e }))),
    );
  }, []);

  useEffect(() => {
    storage.cleanupTargets().then((list) => {
      setTargets(list);
      measure(list);
    });
  }, [measure]);

  const chosen = targets.filter((t) => selected.has(t.id));
  const totalBytes = chosen.reduce((s, t) => s + (estimates[t.id]?.bytes ?? 0), 0);
  const totalFiles = chosen.reduce((s, t) => s + (estimates[t.id]?.files ?? 0), 0);
  const measuring = targets.some((t) => !estimates[t.id]);

  const toggle = (id: string) =>
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const run = async () => {
    setPhase("cleaning");
    setResults({});
    const final = await storage.cleanupRun(
      chosen.map((t) => t.id),
      (r) => setResults((prev) => ({ ...prev, [r.id]: r })),
    );
    setResults(Object.fromEntries(final.map((r) => [r.id, r])));
    setPhase("done");
    measure(targets);
  };

  const freed = Object.values(results).reduce((s, r) => s + r.freedBytes, 0);
  const skipped = Object.values(results).reduce((s, r) => s + r.inUse + r.denied + r.failed, 0);

  return (
    <div className="cleanup">
      <div className="cleanup-list">
        {targets.map((t) => {
          const est = estimates[t.id];
          const res = results[t.id];
          return (
            <label key={t.id} className={`card cleanup-card ${selected.has(t.id) ? "on" : ""}`}>
              <input type="checkbox" checked={selected.has(t.id)} onChange={() => toggle(t.id)} disabled={phase === "cleaning"} />
              <span className="check" />
              <div className="cleanup-body">
                <div className="cleanup-top">
                  <h2>{t.name}</h2>
                  <span className="cleanup-size">
                    {est ? (est.bytes > 0 ? bytes(est.bytes) : "Nothing to clean") : <span className="shimmer">Measuring…</span>}
                  </span>
                </div>
                <p className="muted">{t.description}</p>
                {est && est.files > 0 && (
                  <p className="small muted">
                    {est.files.toLocaleString("en")} files
                    {est.recentFiles > 0 && ` · ${est.recentFiles.toLocaleString("en")} recent files (${bytes(est.recentBytes)}) will be kept`}
                  </p>
                )}
                {t.note && <p className="tip small">💡 {t.note}</p>}
                <div className="paths">
                  {t.paths.map((p) => (
                    <code key={p}>{p}</code>
                  ))}
                </div>
                {res && (
                  <p className="cleanup-result">
                    ✓ Freed {bytes(res.freedBytes)} ({res.deletedFiles.toLocaleString("en")} files)
                    {res.inUse > 0 && ` · ${res.inUse} in use, skipped`}
                    {res.denied > 0 && ` · ${res.denied} need administrator rights`}
                    {res.failed > 0 && ` · ${res.failed} could not be deleted`}
                  </p>
                )}
              </div>
            </label>
          );
        })}
      </div>

      <div className="card cleanup-footer">
        <div>
          {phase === "done" ? (
            <>
              <strong className="freed">{bytes(freed)} freed</strong>
              <p className="muted small">
                {skipped > 0
                  ? `${skipped.toLocaleString("en")} files were skipped because they are in use or protected — that is expected.`
                  : "Everything selected was cleaned."}
              </p>
            </>
          ) : (
            <>
              <strong>{measuring && totalBytes === 0 ? "Measuring…" : `${bytes(totalBytes)} can be freed`}</strong>
              <p className="muted small">{totalFiles.toLocaleString("en")} files in {chosen.length} selected location(s). Files in use are never forced.</p>
            </>
          )}
        </div>
        <button className="btn primary" disabled={phase === "cleaning" || totalFiles === 0} onClick={() => setPhase("confirm")}>
          {phase === "cleaning" ? "Cleaning…" : "Clean up"}
        </button>
      </div>

      <AnimatePresence>
        {phase === "confirm" && (
          <motion.div className="modal-backdrop" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onClick={() => setPhase("ready")}>
            <motion.div
              className="modal"
              initial={{ scale: 0.96, y: 10 }}
              animate={{ scale: 1, y: 0 }}
              exit={{ scale: 0.96, y: 10 }}
              onClick={(e) => e.stopPropagation()}
            >
              <h2>Delete {totalFiles.toLocaleString("en")} files?</h2>
              <p className="muted">
                About {bytes(totalBytes)} from: {chosen.map((t) => t.name).join(", ")}. Deleted files do not go to the
                Recycle Bin and cannot be restored. Files that are in use will be left alone.
              </p>
              <div className="modal-actions">
                <button className="btn ghost" onClick={() => setPhase("ready")}>Cancel</button>
                <button className="btn danger" onClick={run}>Delete files</button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
