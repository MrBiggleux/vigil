import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { bytes, pct, ratio } from "../lib/format";
import { storage, type DirView } from "../lib/storage";
import { ChevronIcon } from "./Icons";

interface TreeProps {
  root: DirView;
  onFocus: (dir: DirView) => void;
}

/** TreeSize-style expandable folder tree. Children are fetched on demand. */
export function DiskTree({ root, onFocus }: TreeProps) {
  return (
    <div className="disk-tree">
      <div className="disk-row disk-header">
        <span>Folder</span>
        <span className="num">Size</span>
        <span className="num">Share</span>
        <span className="num">Files</span>
        <span />
      </div>
      <Level parent={root} depth={0} onFocus={onFocus} />
    </div>
  );
}

function Level({ parent, depth, onFocus }: { parent: DirView; depth: number; onFocus: (d: DirView) => void }) {
  const [children, setChildren] = useState<DirView[] | null>(null);

  useEffect(() => {
    let alive = true;
    storage.children(parent.id).then((c) => alive && setChildren(c));
    return () => {
      alive = false;
    };
  }, [parent.id]);

  if (children === null) return <div className="disk-loading" style={{ paddingLeft: 16 + depth * 18 }}>Loading…</div>;

  return (
    <>
      {children.map((c) => (
        <Row key={c.id} dir={c} parentSize={parent.size} depth={depth} onFocus={onFocus} />
      ))}
      {parent.ownSize > 0 && (
        <div className="disk-row disk-files" style={{ "--depth": depth } as React.CSSProperties}>
          <span className="disk-name">
            <span className="disk-indent" />
            <span className="files-glyph">≡</span>
            <span className="muted">{parent.ownFiles.toLocaleString("en")} files directly in this folder</span>
          </span>
          <span className="num">{bytes(parent.ownSize)}</span>
          <span className="num">{pct(ratio(parent.ownSize, parent.size))}</span>
          <span className="num">{parent.ownFiles.toLocaleString("en")}</span>
          <span />
        </div>
      )}
    </>
  );
}

function Row({ dir, parentSize, depth, onFocus }: { dir: DirView; parentSize: number; depth: number; onFocus: (d: DirView) => void }) {
  const [open, setOpen] = useState(false);
  const share = ratio(dir.size, parentSize);
  const expandable = dir.hasChildren || dir.ownSize > 0;

  return (
    <>
      <div
        className={`disk-row ${open ? "open" : ""}`}
        style={{ "--depth": depth } as React.CSSProperties}
        onDoubleClick={() => dir.hasChildren && onFocus(dir)}
      >
        <button className="disk-name" onClick={() => expandable && setOpen(!open)} title={dir.path}>
          <span className="disk-indent" />
          <ChevronIcon className={`chev ${expandable ? "" : "invisible"}`} />
          <span className="folder-glyph">▰</span>
          <span className="ellipsis">{dir.name}</span>
          {dir.incomplete && <span className="incomplete" title="Some sub-folders could not be read (access denied)">partial</span>}
          <span className="disk-bar" style={{ width: `${Math.max(1, share)}%` }} />
        </button>
        <span className="num strong">{bytes(dir.size)}</span>
        <span className="num">{pct(share, 1)}</span>
        <span className="num">{dir.files.toLocaleString("en")}</span>
        <span className="row-actions">
          {dir.hasChildren && (
            <button className="mini-btn" onClick={() => onFocus(dir)} title="Zoom into this folder">Zoom</button>
          )}
          <button className="mini-btn" onClick={() => storage.reveal(dir.path)} title="Show in Explorer">Show</button>
        </span>
      </div>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.15 }}>
            <Level parent={dir} depth={depth + 1} onFocus={onFocus} />
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
