import { AnimatePresence, motion } from "motion/react";
import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ChevronIcon } from "./Icons";

export interface SelectOption<T extends string> {
  value: T;
  label: ReactNode;
  /** Smaller text under the label. */
  hint?: ReactNode;
}

interface Props<T extends string> {
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  /** Names the list for screen readers. */
  label: string;
  className?: string;
}

/** Lists open right now: a dialog leaves Escape to them (see Modal). */
let openLists = 0;
export const isSelectOpen = () => openLists > 0;

interface Place {
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  maxHeight: number;
}

/**
 * A drop-down list drawn by Vigil, so it follows the theme (a native <select>
 * opens a list drawn by the system). Keyboard: arrows, Home / End, Enter or
 * Space to pick, Escape to close, or type the first letters of an option.
 *
 * React tip: the list is rendered with createPortal into <body>, so a parent
 * with `overflow: hidden` (a dialog body) can't clip it. Events still bubble
 * through the React tree, as if the list were inside the component.
 */
export function Select<T extends string>({ value, options, onChange, label, className = "" }: Props<T>) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [place, setPlace] = useState<Place | null>(null);
  const typed = useRef({ text: "", at: 0 });
  const current = options.find((o) => o.value === value);

  const show = () => {
    setActive(Math.max(0, options.findIndex((o) => o.value === value)));
    setOpen(true);
  };
  const close = (focus = true) => {
    setOpen(false);
    setPlace(null);
    if (focus) button.current?.focus();
  };
  const pick = (i: number) => {
    const o = options[i];
    if (o && o.value !== value) onChange(o.value);
    close();
  };

  // Place the list under the button, or above it when there is no room below.
  useLayoutEffect(() => {
    if (!open || !button.current) return;
    const r = button.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const width = Math.max(r.width, 240);
    const left = Math.min(r.left, window.innerWidth - width - 8);
    setPlace(
      below >= Math.min(260, above)
        ? { left, width, top: r.bottom + 6, maxHeight: below }
        : { left, width, bottom: window.innerHeight - r.top + 6, maxHeight: above },
    );
  }, [open]);

  useEffect(() => {
    if (!open) return;
    openLists++;
    const outside = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!list.current?.contains(t) && !button.current?.contains(t)) close(false);
    };
    const away = () => close(false);
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", away);
    window.addEventListener("blur", away);
    return () => {
      openLists--;
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", away);
      window.removeEventListener("blur", away);
    };
  }, [open]);

  // The list exists once it is placed: focus it then, so the keys go to it.
  const placed = place !== null;
  useEffect(() => {
    if (open && placed) list.current?.focus();
  }, [open, placed]);

  useEffect(() => {
    if (open) list.current?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [open, active]);

  const onButtonKey = (e: KeyboardEvent) => {
    if (open) return onListKey(e);
    if (["ArrowDown", "ArrowUp", "Enter", " "].includes(e.key)) {
      e.preventDefault();
      show();
    }
  };

  const onListKey = (e: KeyboardEvent) => {
    const last = options.length - 1;
    const move: Record<string, number> = { ArrowDown: active + 1, ArrowUp: active - 1, Home: 0, End: last, PageDown: active + 5, PageUp: active - 5 };
    if (e.key in move) {
      e.preventDefault();
      setActive(Math.max(0, Math.min(last, move[e.key])));
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      pick(active);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === "Tab") {
      close(false);
    } else if (e.key.length === 1) {
      // Type-ahead: letters typed within a second add up ("fr" → Français).
      const now = Date.now();
      typed.current = { text: (now - typed.current.at < 1000 ? typed.current.text : "") + e.key.toLowerCase(), at: now };
      const found = options.findIndex((o) => typeof o.label === "string" && o.label.toLowerCase().startsWith(typed.current.text));
      if (found >= 0) setActive(found);
    }
  };

  return (
    <>
      <button
        ref={button}
        type="button"
        className={`select ${open ? "open" : ""} ${className}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        aria-label={label}
        onClick={() => (open ? close() : show())}
        onKeyDown={onButtonKey}
      >
        <span className="select-value">{current?.label ?? "—"}</span>
        <ChevronIcon className="select-chev" width={14} height={14} />
      </button>
      {createPortal(
        <AnimatePresence>
          {open && place && (
            <motion.ul
              ref={list}
              id={id}
              role="listbox"
              aria-label={label}
              aria-activedescendant={`${id}-${active}`}
              tabIndex={-1}
              className="select-list"
              style={place}
              initial={{ opacity: 0, y: place.top !== undefined ? -4 : 4, scale: 0.98 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, scale: 0.98, transition: { duration: 0.1 } }}
              transition={{ type: "spring", stiffness: 600, damping: 40 }}
              onKeyDown={onListKey}
            >
              {options.map((o, i) => (
                <li
                  key={o.value}
                  id={`${id}-${i}`}
                  data-index={i}
                  role="option"
                  aria-selected={o.value === value}
                  className={`select-option ${i === active ? "active" : ""} ${o.value === value ? "selected" : ""}`}
                  onPointerMove={() => setActive(i)}
                  onClick={() => pick(i)}
                >
                  <span className="select-check" aria-hidden>{o.value === value ? "✓" : ""}</span>
                  <span>
                    {o.label}
                    {o.hint && <small>{o.hint}</small>}
                  </span>
                </li>
              ))}
            </motion.ul>
          )}
        </AnimatePresence>,
        document.body,
      )}
    </>
  );
}
