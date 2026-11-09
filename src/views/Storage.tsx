import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { DiskTree } from "../components/DiskTree";
import { InfoTip } from "../components/InfoTip";
import { bytes, pct, ratio, tone } from "../lib/format";
import { useScan, scanStore } from "../lib/scanStore";
import { storage, type DirView, type VolumeInfo } from "../lib/storage";
import { Cleanup } from "./Cleanup";

type Tab = "usage" | "cleanup";

export function Storage() {
  const [tab, setTab] = useState<Tab>("usage");
  return (
    <div className="view">
      <header className="view-head">
        <div>
          <h1>Storage</h1>
          <p className="muted">See what fills your drives, folder by folder, and safely clear disposable files.</p>
        </div>
        <div className="segmented">
          <button className={tab === "usage" ? "on" : ""} onClick={() => setTab("usage")}>Space usage</button>
          <button className={tab === "cleanup" ? "on" : ""} onClick={() => setTab("cleanup")}>Clean up</button>
        </div>
      </header>
      {tab === "usage" ? <SpaceUsage /> : <Cleanup />}
    </div>
  );
}

function SpaceUsage() {
  const scan = useScan();
  const [volumes, setVolumes] = useState<VolumeInfo[]>([]);
  const [focus, setFocus] = useState<DirView | null>(null);
  const [crumbs, setCrumbs] = useState<DirView[]>([]);

  useEffect(() => {
    storage.volumes().then(setVolumes);
  }, [scan.phase]);

  // Reset the zoom whenever a new scan finishes.
  useEffect(() => {
    setFocus(scan.summary?.root ?? null);
  }, [scan.summary]);

  useEffect(() => {
    if (focus) storage.ancestors(focus.id).then(setCrumbs);
  }, [focus]);

  const pickFolder = async () => {
    const path = await storage.pickFolder();
    if (path) scanStore.start(path);
  };

  const scanning = scan.phase === "scanning";

  return (
    <>
      <div className="volume-grid">
        {volumes.map((v) => {
          const used = ratio(v.total - v.available, v.total);
          return (
            <section key={v.mountPoint} className={`card volume tone-${tone(used, 85, 93)}`}>
              <div className="volume-top">
                <div>
                  <h2>{v.mountPoint} <span className="muted small">{v.name}</span></h2>
                  <p className="muted small">{v.kind} · {v.fileSystem} · {bytes(v.total)}</p>
                </div>
                <button className="btn" disabled={scanning} onClick={() => scanStore.start(v.mountPoint)}>Analyze</button>
              </div>
              <div className="volume-bar">
                <motion.span initial={{ width: 0 }} animate={{ width: `${used}%` }} transition={{ type: "spring", stiffness: 90, damping: 20 }} />
              </div>
              <p className="volume-verdict">{v.verdict}</p>
            </section>
          );
        })}
        <button className="card volume pick" disabled={scanning} onClick={pickFolder}>
          <span className="pick-plus">＋</span>
          <span>Analyze a folder…</span>
        </button>
      </div>

      {scan.error && <p className="notice error">{scan.error}</p>}

      <AnimatePresence mode="wait">
        {scanning && (
          <motion.section key="progress" className="card scan-progress" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }}>
            <div className="scan-head">
              <div className="scan-spinner" />
              <div>
                <h2>Analyzing {scan.path}</h2>
                <p className="muted small ellipsis scan-current">{scan.progress?.current ?? "Starting…"}</p>
              </div>
              <button className="btn ghost" onClick={() => scanStore.cancel()}>Stop</button>
            </div>
            <div className="scan-counters">
              <Counter label="Measured" value={bytes(scan.progress?.bytes ?? 0)} />
              <Counter label="Files" value={(scan.progress?.files ?? 0).toLocaleString("en")} />
              <Counter label="Folders" value={(scan.progress?.dirs ?? 0).toLocaleString("en")} />
            </div>
          </motion.section>
        )}

        {scan.phase === "done" && scan.summary && focus && (
          <motion.div key="result" className="scan-result" initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }}>
            <section className="card">
              <header className="card-head">
                <nav className="crumbs">
                  {crumbs.map((c, i) => (
                    <span key={c.id}>
                      {i > 0 && <span className="crumb-sep">›</span>}
                      <button className={c.id === focus.id ? "current" : ""} onClick={() => setFocus(c)}>{c.name}</button>
                    </span>
                  ))}
                </nav>
                <span className="muted small">
                  {bytes(focus.size)} · {focus.files.toLocaleString("en")} files · {focus.dirs.toLocaleString("en")} folders
                </span>
              </header>
              <TopBar parent={focus} />
              <p className="muted small scan-meta">
                {scan.summary.cancelled ? "Scan stopped early — figures are partial. " : ""}
                Scanned in {(scan.summary.durationMs / 1000).toFixed(1)} s.
                {scan.summary.inaccessible > 0 &&
                  ` ${scan.summary.inaccessible.toLocaleString("en")} folders could not be read (run Vigil as administrator to include them).`}
                {" "}Double-click a folder to zoom in.
              </p>
              <DiskTree key={focus.id} root={focus} onFocus={setFocus} />
            </section>

            <section className="card">
              <header className="card-head">
                <h2>Largest files <InfoTip text="The 100 biggest single files found. Large .vhdx, .iso, .ost or backup files are frequent surprises." /></h2>
              </header>
              <ul className="big-files">
                {scan.largestFiles.slice(0, 25).map((f) => (
                  <li key={f.path}>
                    <div className="big-file-top">
                      <span className="ellipsis" title={f.path}>{fileName(f.path)}</span>
                      <span className="num strong">{bytes(f.size)}</span>
                    </div>
                    <div className="big-file-bottom">
                      <span className="ellipsis muted small" title={f.path}>{folderOf(f.path)}</span>
                      <button className="mini-btn" onClick={() => storage.reveal(f.path)}>Show</button>
                    </div>
                    <div className="mem-track">
                      <span className="mem-phys" style={{ width: `${ratio(f.size, scan.largestFiles[0].size)}%` }} />
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          </motion.div>
        )}

        {scan.phase === "idle" && !scan.error && (
          <motion.div key="idle" className="card empty-state" initial={{ opacity: 0 }} animate={{ opacity: 1 }}>
            <h2>Where did my disk space go?</h2>
            <p className="muted">
              Pick a drive or a folder. Vigil measures every folder (using all processor cores) and ranks them from the
              biggest to the smallest, like TreeSize. Nothing is changed on your disk.
            </p>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

function Counter({ label, value }: { label: string; value: string }) {
  return (
    <div className="counter">
      <span className="counter-value">{value}</span>
      <span className="counter-label">{label}</span>
    </div>
  );
}

const PALETTE = ["var(--accent)", "var(--accent-2)", "var(--cat-communication)", "var(--cat-media)", "var(--busy)", "var(--cat-office)"];

/** Proportional bar of the biggest sub-folders of the focused folder. */
function TopBar({ parent }: { parent: DirView }) {
  const [children, setChildren] = useState<DirView[]>([]);
  useEffect(() => {
    storage.children(parent.id).then(setChildren);
  }, [parent.id]);
  const top = children.slice(0, 6);
  const rest = parent.size - top.reduce((s, c) => s + c.size, 0);
  return (
    <div className="topbar-wrap">
      <div className="stack-bar">
        {top.map((c, i) => (
          <motion.span
            key={c.id}
            className="seg"
            style={{ background: PALETTE[i] }}
            initial={{ width: 0 }}
            animate={{ width: `${ratio(c.size, parent.size)}%` }}
            transition={{ type: "spring", stiffness: 110, damping: 22 }}
            title={`${c.name}: ${bytes(c.size)}`}
          />
        ))}
        {rest > 0 && <span className="seg seg-other" style={{ width: `${ratio(rest, parent.size)}%` }} />}
      </div>
      <div className="topbar-legend">
        {top.map((c, i) => (
          <span key={c.id}>
            <span className="swatch" style={{ background: PALETTE[i] }} /> {c.name} <em>{pct(ratio(c.size, parent.size))}</em>
          </span>
        ))}
      </div>
    </div>
  );
}

function fileName(path: string) {
  return path.split(/[\\/]/).pop() ?? path;
}

function folderOf(path: string) {
  const parts = path.split(/[\\/]/);
  parts.pop();
  return parts.join(path.includes("\\") ? "\\" : "/");
}
