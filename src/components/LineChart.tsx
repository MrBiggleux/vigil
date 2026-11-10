import { useLayoutEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { getT, intlTag, useT } from "../i18n";

export interface Series {
  id: string;
  label: string;
  /** A CSS colour, usually a variable: "var(--series-1)". */
  color: string;
  /** One value per time; null where the series has no data (app not running). */
  values: (number | null)[];
  dashed?: boolean;
}

interface Props {
  series: Series[];
  /** Timestamps (ms), one per value. */
  times: number[];
  format: (v: number) => string;
  /** Fixed top of the scale (100 for percentages); otherwise a round number above the data. */
  max?: number;
  height?: number;
  /** Describes the chart for screen readers. */
  label: string;
  /** Hide the legend (a single series named by the chart title). */
  legend?: boolean;
  /** Values are bytes: round the scale to binary steps (1, 2, 4… GB). */
  binary?: boolean;
  /** Shaded periods (timestamps in ms), e.g. slowdowns or time without measurements. */
  bands?: ChartBand[];
  /** "ago" (default): "2 min ago … now". "clock": times of day (and days for long periods). */
  axis?: "ago" | "clock";
  /** Called with the index of the point clicked. */
  onPick?: (index: number) => void;
  /** Index of a point to mark with a vertical line. */
  selected?: number | null;
}

export interface ChartBand {
  from: number;
  to: number;
  /** A CSS class: chart-band-<kind>. */
  kind: string;
}

/** "14:32", or "Tue 14:32" when the period spans several days. */
function clock(ms: number, withDay: boolean): string {
  const tag = intlTag();
  const time = new Date(ms).toLocaleTimeString(tag, { hour: "2-digit", minute: "2-digit" });
  if (!withDay) return time;
  return `${new Date(ms).toLocaleDateString(tag, { weekday: "short" })} ${time}`;
}

const PAD = { top: 10, right: 12, bottom: 22, left: 52 };
/** Direct labels at the line ends, only while they stay readable. */
const MAX_DIRECT_LABELS = 4;

/** A round number ≥ v: 1, 2, 2.5, 5 × 10ⁿ. */
function niceCeil(v: number): number {
  if (v <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  for (const m of [1, 2, 2.5, 5, 10]) if (m * p >= v) return m * p;
  return 10 * p;
}

/** A round number of bytes ≥ v, so the ticks read 1, 2, 3, 4 GB. */
function niceBytesCeil(v: number): number {
  if (v <= 0) return 1024;
  const p = 1024 ** Math.floor(Math.log(v) / Math.log(1024));
  for (const m of [1, 2, 4, 8, 16, 20, 40, 80, 100, 200, 400, 800, 1000, 1024]) if (m * p >= v) return m * p;
  return 1024 * p;
}

function ago(ms: number): string {
  const t = getT().common.time;
  const s = Math.round(ms / 1000);
  if (s < 5) return t.now;
  if (s < 60) return t.secondsAgo(s);
  const m = Math.floor(s / 60);
  const r = s % 60;
  return r >= 30 ? t.minutesSecondsAgo(m, r) : t.minutesAgo(m);
}

/**
 * Lines over time in plain SVG, with a crosshair and a tooltip on hover.
 *
 * React tip: measuring the element in useLayoutEffect (before the browser paints)
 * gives the real pixel width, so text and strokes stay crisp at any size.
 */
export function LineChart({ series, times, format, max, height = 200, label, legend = true, binary = false, bands = [], axis = "ago", onPick, selected = null }: Props) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(600);
  const [hover, setHover] = useState<number | null>(null);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setWidth(Math.max(200, Math.round(e.contentRect.width))));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const n = times.length;
  const top = useMemo(() => {
    if (max !== undefined) return max;
    let m = 0;
    for (const s of series) for (const v of s.values) if (v !== null && v > m) m = v;
    return binary ? niceBytesCeil(m * 1.1) : niceCeil(m * 1.1);
  }, [series, max, binary]);

  const plotW = width - PAD.left - PAD.right;
  const plotH = height - PAD.top - PAD.bottom;
  const x = (i: number) => PAD.left + (n <= 1 ? plotW : (i / (n - 1)) * plotW);
  const y = (v: number) => PAD.top + plotH - (Math.min(v, top) / top) * plotH;

  // React tip: hovering re-renders the chart at every pointer move. The paths
  // (hundreds of points per line) only depend on the data and the size, so
  // useMemo builds them once per report instead of once per mouse move.
  const paths = useMemo(
    () =>
      series.map((s) => {
        const parts: string[] = [];
        let pen = false;
        for (let i = 0; i < s.values.length; i++) {
          const v = s.values[i];
          if (v === null || v === undefined) {
            pen = false;
            continue;
          }
          const px = PAD.left + (n <= 1 ? plotW : (i / (n - 1)) * plotW);
          const py = PAD.top + plotH - (Math.min(v, top) / top) * plotH;
          parts.push(`${pen ? "L" : "M"}${px.toFixed(1)},${py.toFixed(1)}`);
          pen = true;
        }
        return parts.join("");
      }),
    [series, n, plotW, plotH, top],
  );

  // Direct labels at the right end, nudged apart so they never overlap.
  const ends = series
    .map((s, k) => {
      const last = s.values.length - 1;
      const v = s.values[last];
      return v === null || v === undefined ? null : { k, y: y(v), label: s.label };
    })
    .filter((e): e is { k: number; y: number; label: string } => e !== null)
    .sort((a, b) => a.y - b.y);
  for (let i = 1; i < ends.length; i++) {
    if (ends[i].y - ends[i - 1].y < 15) ends[i].y = ends[i - 1].y + 15;
  }
  const directLabels = series.length >= 2 && series.length <= MAX_DIRECT_LABELS;

  const ticks = [0, 0.25, 0.5, 0.75, 1].map((f) => f * top);
  const span = n > 1 ? times[n - 1] - times[0] : 0;
  // Times are evenly spaced: a timestamp maps linearly onto the x axis.
  const xAt = (ms: number) =>
    span > 0 ? PAD.left + Math.max(0, Math.min(1, (ms - times[0]) / span)) * plotW : PAD.left;
  const multiDay = span > 20 * 3600_000;
  const clockTicks =
    axis === "clock" && span > 0 ? [0, 0.25, 0.5, 0.75, 1].map((f) => times[0] + f * span) : [];

  const onMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (n < 2) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const px = e.clientX - rect.left;
    const i = Math.round(((px - PAD.left) / plotW) * (n - 1));
    setHover(Math.max(0, Math.min(n - 1, i)));
  };

  const hovered =
    hover === null
      ? []
      : series
          .map((s) => ({ s, v: s.values[hover] }))
          .filter((r): r is { s: Series; v: number } => r.v !== null && r.v !== undefined)
          .sort((a, b) => b.v - a.v);

  return (
    <div className="line-chart" ref={box}>
      {legend && series.length >= 2 && (
        <ul className="chart-legend">
          {series.map((s) => (
            <li key={s.id}>
              <span className={`legend-swatch ${s.dashed ? "dashed" : ""}`} style={{ color: s.color }} />
              {s.label}
            </li>
          ))}
        </ul>
      )}
      <svg
        width={width}
        height={height}
        role="img"
        aria-label={label}
        onPointerMove={onMove}
        onPointerLeave={() => setHover(null)}
        onClick={() => onPick && hover !== null && onPick(hover)}
        style={onPick ? { cursor: "pointer" } : undefined}
      >
        {ticks.map((t, i) => (
          <g key={i}>
            <line className="chart-grid" x1={PAD.left} x2={width - PAD.right} y1={y(t)} y2={y(t)} />
            <text className="chart-tick" x={PAD.left - 8} y={y(t)} dy="0.32em" textAnchor="end">
              {format(t)}
            </text>
          </g>
        ))}
        {bands.map((b, i) => {
          const x1 = xAt(b.from);
          // Short periods stay visible on long charts.
          const x2 = Math.max(x1 + 4, xAt(b.to));
          return <rect key={i} className={`chart-band chart-band-${b.kind}`} x={x1} y={PAD.top} width={x2 - x1} height={plotH} />;
        })}
        {clockTicks.map((ms, i) => (
          <text
            key={i}
            className="chart-tick"
            x={xAt(ms)}
            y={height - 6}
            textAnchor={i === 0 ? "start" : i === clockTicks.length - 1 ? "end" : "middle"}
          >
            {clock(ms, multiDay)}
          </text>
        ))}
        {axis === "ago" && span > 0 && (
          <>
            <text className="chart-tick" x={PAD.left} y={height - 6}>{ago(span)}</text>
            <text className="chart-tick" x={width - PAD.right} y={height - 6} textAnchor="end">{t.common.time.now}</text>
          </>
        )}

        {paths.map((d, k) => (
          <path
            key={series[k].id}
            d={d}
            className="chart-line"
            stroke={series[k].color}
            strokeDasharray={series[k].dashed ? "5 4" : undefined}
          />
        ))}

        {selected !== null && selected < n && (
          <line className="chart-selected" x1={x(selected)} x2={x(selected)} y1={PAD.top} y2={PAD.top + plotH} />
        )}
        {hover !== null && (
          <g>
            <line className="chart-crosshair" x1={x(hover)} x2={x(hover)} y1={PAD.top} y2={PAD.top + plotH} />
            {series.map((s) => {
              const v = s.values[hover];
              return v === null || v === undefined ? null : (
                <circle key={s.id} className="chart-dot" cx={x(hover)} cy={y(v)} r={4} fill={s.color} />
              );
            })}
          </g>
        )}

        {hover === null &&
          directLabels &&
          ends.map((e) => (
            <g key={series[e.k].id}>
              <circle className="chart-dot" cx={x(n - 1)} cy={y(series[e.k].values[n - 1] ?? 0)} r={4} fill={series[e.k].color} />
              <text className="chart-end-label" x={x(n - 1) - 8} y={e.y} dy="-0.5em" textAnchor="end">
                {e.label}
              </text>
            </g>
          ))}
      </svg>

      {hover !== null && hovered.length > 0 && (
        <div
          className="chart-tooltip"
          style={{
            left: Math.min(x(hover) + 12, width - 190),
            top: PAD.top,
          }}
        >
          <div className="chart-tooltip-time">{axis === "clock" ? clock(times[hover], multiDay) : ago(times[n - 1] - times[hover])}</div>
          {hovered.map(({ s, v }) => (
            <div key={s.id} className="chart-tooltip-row">
              <span className={`legend-swatch ${s.dashed ? "dashed" : ""}`} style={{ color: s.color }} />
              <span className="ellipsis">{s.label}</span>
              <strong>{format(v)}</strong>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
