import { tone as toneOf } from "../lib/format";

interface GaugeProps {
  value: number; // 0–100
  size?: number;
  stroke?: number;
  busyAt?: number;
  hotAt?: number;
  children?: React.ReactNode;
}

/** Circular progress ring. The CSS transition on stroke-dashoffset animates it. */
export function Gauge({ value, size = 112, stroke = 9, busyAt, hotAt, children }: GaugeProps) {
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const clamped = Math.max(0, Math.min(100, value));
  return (
    <div className={`gauge tone-${toneOf(clamped, busyAt, hotAt)}`} style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`}>
        <circle className="gauge-track" cx={size / 2} cy={size / 2} r={r} strokeWidth={stroke} />
        <circle
          className="gauge-value"
          cx={size / 2}
          cy={size / 2}
          r={r}
          strokeWidth={stroke}
          strokeDasharray={c}
          strokeDashoffset={c * (1 - clamped / 100)}
          transform={`rotate(-90 ${size / 2} ${size / 2})`}
        />
      </svg>
      <div className="gauge-label">{children}</div>
    </div>
  );
}
