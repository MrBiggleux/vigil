import { useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { InfoIcon } from "./Icons";

const WIDTH = 260;
const GAP = 8;
const MARGIN = 8;

/**
 * A small (i) that reveals a plain-English explanation on hover or focus.
 *
 * React tip: the bubble is rendered with createPortal into <body> and placed
 * with `position: fixed` (like Select's list), so a card with
 * `overflow: hidden` (the metric cards) can't clip it. It goes under the (i),
 * or above it when there is no room below, and stays inside the window.
 */
export function InfoTip({ text }: { text: string }) {
  const anchor = useRef<HTMLSpanElement>(null);
  const bubble = useRef<HTMLSpanElement>(null);
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(
    null,
  );

  // Measure once the bubble exists (its height depends on the text).
  useLayoutEffect(() => {
    if (!open || !anchor.current || !bubble.current) {
      setPlace(null);
      return;
    }
    const a = anchor.current.getBoundingClientRect();
    const h = bubble.current.offsetHeight;
    const width = Math.min(WIDTH, window.innerWidth - 2 * MARGIN);
    const left = Math.min(
      Math.max(a.left + a.width / 2 - width / 2, MARGIN),
      window.innerWidth - width - MARGIN,
    );
    const below = a.bottom + GAP + h <= window.innerHeight - MARGIN;
    setPlace({
      left,
      top: below ? a.bottom + GAP : Math.max(MARGIN, a.top - GAP - h),
    });
  }, [open, text]);

  const show = () => setOpen(true);
  const hide = () => setOpen(false);

  return (
    <span
      ref={anchor}
      className="infotip"
      tabIndex={0}
      aria-label={text}
      onMouseEnter={show}
      onMouseLeave={hide}
      onFocus={show}
      onBlur={hide}
    >
      <InfoIcon />
      {open &&
        createPortal(
          <span
            ref={bubble}
            className={`infotip-bubble ${place ? "shown" : ""}`}
            role="tooltip"
            style={{
              left: place?.left ?? 0,
              top: place?.top ?? 0,
              width: Math.min(WIDTH, window.innerWidth - 2 * MARGIN),
            }}
          >
            {text}
          </span>,
          document.body,
        )}
    </span>
  );
}
