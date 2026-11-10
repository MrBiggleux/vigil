import { useEffect, useRef } from "react";

/**
 * Calls `fn` every `ms` while the window is visible. Hidden or minimised, the
 * timer stops; when the window comes back, `fn` runs once if a tick was missed.
 *
 * React tip: `fn` is kept in a ref, so a new function at each render doesn't
 * restart the timer — only `ms` (and the deps you pass) do.
 */
export function useVisibleInterval(fn: () => void, ms: number, deps: unknown[] = []) {
  const saved = useRef(fn);
  saved.current = fn;
  useEffect(() => {
    let timer = 0;
    let missed = false;
    const tick = () => (document.hidden ? (missed = true) : saved.current());
    const onVisibility = () => {
      if (document.hidden) {
        window.clearInterval(timer);
        timer = 0;
      } else {
        if (missed) saved.current();
        missed = false;
        if (!timer) timer = window.setInterval(tick, ms);
      }
    };
    timer = window.setInterval(tick, ms);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ms, ...deps]);
}
