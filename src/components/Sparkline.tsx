import { useId } from "react";

interface SparklineProps {
  values: number[]; // 0–100
  capacity?: number; // number of slots on the x axis
  height?: number;
  className?: string;
}

/** Tiny area chart drawn with plain SVG — no chart library needed. */
export function Sparkline({ values, capacity = 90, height = 48, className = "" }: SparklineProps) {
  const id = useId(); // unique per instance, for the gradient reference
  const width = 300;
  if (values.length < 2) return <svg className={`sparkline ${className}`} viewBox={`0 0 ${width} ${height}`} />;

  // Stretch to the full width until the history fills up, then scroll.
  const slots = Math.min(capacity, Math.max(values.length, 2));
  values = values.slice(-slots);
  const step = width / (slots - 1);
  const offset = (slots - values.length) * step;
  const y = (v: number) => height - (Math.max(0, Math.min(100, v)) / 100) * (height - 2) - 1;
  const points = values.map((v, i) => `${(offset + i * step).toFixed(1)},${y(v).toFixed(1)}`);
  const line = `M${points.join(" L")}`;
  const area = `${line} L${width},${height} L${offset.toFixed(1)},${height} Z`;

  return (
    <svg className={`sparkline ${className}`} viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none">
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="currentColor" stopOpacity="0.35" />
          <stop offset="1" stopColor="currentColor" stopOpacity="0" />
        </linearGradient>
      </defs>
      <path d={area} fill={`url(#${id})`} />
      <path d={line} fill="none" stroke="currentColor" strokeWidth="1.6" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
