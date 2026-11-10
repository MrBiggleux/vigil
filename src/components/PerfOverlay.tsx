import { useEffect, useState } from "react";
import { bytes, num } from "../lib/format";

interface Sample {
  heap: number | null;
  nodes: number;
  fps: number;
}

/** Chromium (and so WebView2) exposes the JS heap; other engines don't. */
type MemoryInfo = { usedJSHeapSize: number };

/**
 * Vigil's own footprint, for the curious: Ctrl+Shift+D shows a small box with
 * the interface's JavaScript memory, the number of page elements and the
 * frame rate. Nothing runs while it is closed.
 */
export function PerfOverlay() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === "d") {
        e.preventDefault();
        setOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return open ? <Panel /> : null;
}

function Panel() {
  const [s, setS] = useState<Sample | null>(null);
  const [frames, setFrames] = useState(0);

  // Counts frames actually drawn: a busy interface drops below 60.
  useEffect(() => {
    let n = 0;
    let id = requestAnimationFrame(function count() {
      n++;
      id = requestAnimationFrame(count);
    });
    const timer = window.setInterval(() => {
      setFrames(n);
      n = 0;
    }, 1000);
    return () => {
      cancelAnimationFrame(id);
      window.clearInterval(timer);
    };
  }, []);

  const sample = () => {
    const mem = (performance as Performance & { memory?: MemoryInfo }).memory;
    setS({ heap: mem?.usedJSHeapSize ?? null, nodes: document.getElementsByTagName("*").length, fps: frames });
  };
  // Refreshed with the frame count, once per second, only while the box is open.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(sample, [frames]);

  return (
    <div className="perf-overlay" role="status">
      <strong>Vigil</strong>
      <span>JS {s?.heap != null ? bytes(s.heap) : "—"}</span>
      <span>DOM {s ? num(s.nodes, 0) : "—"}</span>
      <span>{s ? s.fps : "—"} fps</span>
    </div>
  );
}
