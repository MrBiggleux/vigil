import { AnimatePresence, motion } from "motion/react";
import { useT } from "../i18n";
import { isSelectOpen } from "./Select";
import { useEffect, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";

interface Size {
  width: number;
  height: number;
}

const MIN = { width: 520, height: 360 };

function readSize(key: string): Size | null {
  try {
    const raw = localStorage.getItem(`vigil.modal.${key}`);
    return raw ? (JSON.parse(raw) as Size) : null;
  } catch {
    return null;
  }
}

function writeSize(key: string, size: Size | null) {
  try {
    if (size) localStorage.setItem(`vigil.modal.${key}`, JSON.stringify(size));
    else localStorage.removeItem(`vigil.modal.${key}`);
  } catch {
    /* storage unavailable: the size just isn't remembered */
  }
}

interface ModalProps {
  open: boolean;
  title: ReactNode;
  icon?: ReactNode;
  onClose: () => void;
  children: ReactNode;
  width?: number;
  height?: number;
  className?: string;
  /** Resizable (corner grip) and maximisable (button, or double-click the title); the size is remembered under this key. */
  resizable?: string;
}

/** A dialog over the app, like Gitsune's: Escape or a click outside closes it. */
export function Modal({ open, title, icon, onClose, children, width = 560, height, className = "", resizable }: ModalProps) {
  const t = useT().common;
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<Size | null>(() => (resizable ? readSize(resizable) : null));
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      // An open drop-down list takes Escape for itself: it closes, not the dialog.
      if (e.key === "Escape" && !isSelectOpen()) {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open, onClose]);

  // React tip: pointer capture keeps the drag going even when the cursor leaves the grip.
  const startResize = (e: ReactPointerEvent<HTMLSpanElement>) => {
    const el = box.current;
    if (!el || !resizable) return;
    e.preventDefault();
    const grip = e.currentTarget;
    grip.setPointerCapture(e.pointerId);
    const start = { x: e.clientX, y: e.clientY, ...el.getBoundingClientRect().toJSON() } as { x: number; y: number; width: number; height: number };
    let last: Size | null = null;
    const move = (ev: PointerEvent) => {
      // The dialog is centred: growing by d moves each edge by d/2, so the grip follows the cursor at 2×.
      last = {
        width: Math.round(Math.min(window.innerWidth - 32, Math.max(MIN.width, start.width + (ev.clientX - start.x) * 2))),
        height: Math.round(Math.min(window.innerHeight - 32, Math.max(MIN.height, start.height + (ev.clientY - start.y) * 2))),
      };
      setSize(last);
    };
    const up = () => {
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", up);
      if (last) writeSize(resizable, last);
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", up);
  };

  const resetSize = () => {
    setSize(null);
    if (resizable) writeSize(resizable, null);
  };

  const style: CSSProperties = maximized ? {} : { width: size?.width ?? width, height: size?.height ?? height };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="modal-backdrop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
          onMouseDown={(e) => e.target === e.currentTarget && onClose()}
        >
          <motion.div
            ref={box}
            className={`dialog ${className} ${maximized ? "maximized" : ""}`}
            role="dialog"
            aria-modal
            style={style}
            initial={{ opacity: 0, y: 14, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 8, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 420, damping: 32 }}
          >
            <header
              className="dialog-header"
              onDoubleClick={(e) => resizable && !(e.target as Element).closest("button") && setMaximized((m) => !m)}
            >
              {icon && <span className="dialog-icon">{icon}</span>}
              <h2>{title}</h2>
              {resizable && (
                <button className="icon-btn" title={maximized ? t.restoreSize : t.maximize} onClick={() => setMaximized((m) => !m)}>
                  {maximized ? "❐" : "□"}
                </button>
              )}
              <button className="icon-btn" title={t.closeEsc} onClick={onClose}>✕</button>
            </header>
            <div className="dialog-body">{children}</div>
            {resizable && !maximized && (
              <span className="dialog-resize" aria-hidden onPointerDown={startResize} onDoubleClick={resetSize} title={t.resizeHint} />
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
