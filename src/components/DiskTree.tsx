import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { intlTag, useT } from "../i18n";
import { bytes, pct, ratio } from "../lib/format";
import { storage, type DirView } from "../lib/storage";
import { ChevronIcon } from "./Icons";

interface TreeProps {
  root: DirView;
  onFocus: (dir: DirView) => void;
}

/** TreeSize-style expandable folder tree. Children are fetched on demand. */
export function DiskTree({ root, onFocus }: TreeProps) {
  const t = useT().storage.tree;
  return (
    <div className="disk-tree">
      <div className="disk-row disk-header">
        <span>{t.folder}</span>
        <span className="num">{t.size}</span>
        <span className="num">{t.share}</span>
        <span className="num">{t.files}</span>
        <span />
      </div>
      <Level parent={root} depth={0} onFocus={onFocus} />
    </div>
  );
}

function Level({ parent, depth, onFocus }: { parent: DirView; depth: number; onFocus: (d: DirView) => void }) {
  const t = useT();
  const [children, setChildren] = useState<DirView[] | null>(null);

  useEffect(() => {
    let alive = true;
    storage.children(parent.id).then((c) => alive && setChildren(c));
    return () => {
      alive = false;
    };
  }, [parent.id]);

  if (children === null) return <div className="disk-loading" style={{ paddingLeft: 16 + depth * 18 }}>{t.common.loading}</div>;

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
            <span className="muted">{t.storage.tree.filesHere(parent.ownFiles)}</span>
          </span>
          <span className="num">{bytes(parent.ownSize)}</span>
          <span className="num">{pct(ratio(parent.ownSize, parent.size))}</span>
          <span className="num">{parent.ownFiles.toLocaleString(intlTag())}</span>
          <span />
        </div>
      )}
    </>
  );
}

function Row({ dir, parentSize, depth, onFocus }: { dir: DirView; parentSize: number; depth: number; onFocus: (d: DirView) => void }) {
  const t = useT().storage.tree;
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
          {dir.incomplete && <span className="incomplete" title={t.partialTip}>{t.partial}</span>}
          <span className="disk-bar" style={{ width: `${Math.max(1, share)}%` }} />
        </button>
        <span className="num strong">{bytes(dir.size)}</span>
        <span className="num">{pct(share, 1)}</span>
        <span className="num">{dir.files.toLocaleString(intlTag())}</span>
        <span className="row-actions">
          {dir.hasChildren && (
            <button className="mini-btn" onClick={() => onFocus(dir)} title={t.zoomTip}>{t.zoom}</button>
          )}
          <button className="mini-btn" onClick={() => storage.reveal(dir.path)} title={t.showTip}>{t.show}</button>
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
