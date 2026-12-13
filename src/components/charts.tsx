import { useId } from "react";

/** Circular gauge (0–100). */
export function RingGauge({ value, size = 112, stroke = 10, label, sublabel, tone = "accent" }: { value: number; size?: number; stroke?: number; label: string; sublabel?: string; tone?: "accent" | "ok" | "warn" | "danger" }) {
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const v = Math.max(0, Math.min(100, value));
  const color = { accent: "var(--app-accent)", ok: "var(--app-green)", warn: "var(--app-yellow)", danger: "var(--app-red)" }[tone];
  return (
    <div className="relative shrink-0" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} role="img" aria-label={`${label} ${sublabel ?? ""}`}>
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--app-line)" strokeWidth={stroke} />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke={color}
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={`${(v / 100) * c} ${c}`}
          transform={`rotate(-90 ${size / 2} ${size / 2})`}
          style={{ transition: "stroke-dasharray 600ms ease" }}
        />
      </svg>
      <div className="absolute inset-0 flex flex-col items-center justify-center">
        <div className="tabular font-display text-[22px] font-semibold leading-none">{label}</div>
        {sublabel && <div className="mt-1 text-[11px] text-muted">{sublabel}</div>}
      </div>
    </div>
  );
}

export interface Series {
  name: string;
  values: number[];
  color: string;
}

/** Simple responsive line/area chart for 0–100 percentages. */
export function LineChart({ series, height = 150, max = 100, points = 60 }: { series: Series[]; height?: number; max?: number; points?: number }) {
  const gid = useId().replace(/:/g, "");
  const w = 600;
  const h = height;
  const pad = { l: 30, r: 8, t: 8, b: 16 };
  const iw = w - pad.l - pad.r;
  const ih = h - pad.t - pad.b;
  const x = (i: number) => pad.l + (i / (points - 1)) * iw;
  const y = (v: number) => pad.t + ih - (Math.max(0, Math.min(max, v)) / max) * ih;
  return (
    <div>
      <svg viewBox={`0 0 ${w} ${h}`} className="block w-full" style={{ height }} preserveAspectRatio="none" role="img" aria-label={series.map((s) => s.name).join(" and ") + " history"}>
        <defs>
          {series.map((s, i) => (
            <linearGradient key={i} id={`${gid}-g${i}`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor={s.color} stopOpacity="0.22" />
              <stop offset="1" stopColor={s.color} stopOpacity="0" />
            </linearGradient>
          ))}
        </defs>
        {[0, 25, 50, 75, 100].map((t) => (
          <g key={t}>
            <line x1={pad.l} x2={w - pad.r} y1={y(t)} y2={y(t)} stroke="var(--app-line)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
            <text x={pad.l - 6} y={y(t) + 3} textAnchor="end" fontSize="9" fill="var(--app-subtle)">
              {t}
            </text>
          </g>
        ))}
        {series.map((s, i) => {
          const vals = s.values.slice(-points);
          const offset = points - vals.length;
          if (vals.length < 2) return null;
          const line = vals.map((v, j) => `${j === 0 ? "M" : "L"}${x(j + offset).toFixed(1)},${y(v).toFixed(1)}`).join(" ");
          const area = `${line} L${x(points - 1)},${y(0)} L${x(offset)},${y(0)} Z`;
          return (
            <g key={s.name}>
              <path d={area} fill={`url(#${gid}-g${i})`} />
              <path d={line} fill="none" stroke={s.color} strokeWidth="2" vectorEffect="non-scaling-stroke" strokeLinejoin="round" />
            </g>
          );
        })}
      </svg>
      <div className="mt-2 flex gap-4 pl-[30px] text-[12px] text-muted">
        {series.map((s) => (
          <span key={s.name} className="inline-flex items-center gap-1.5">
            <span className="inline-block h-0.5 w-3 rounded-full" style={{ background: s.color }} />
            {s.name}
            <span className="tabular font-medium text-fg">{s.values.length ? `${s.values[s.values.length - 1].toFixed(0)}%` : "—"}</span>
          </span>
        ))}
      </div>
    </div>
  );
}

/** Horizontal stacked bar. */
export function StackBar({ parts, height = 8 }: { parts: { value: number; color: string; label: string }[]; height?: number }) {
  const total = parts.reduce((a, p) => a + p.value, 0) || 1;
  return (
    <div className="flex w-full overflow-hidden rounded-full bg-hover" style={{ height }} role="img" aria-label={parts.map((p) => p.label).join(", ")}>
      {parts.map((p) => (
        <div key={p.label} title={p.label} style={{ width: `${(p.value / total) * 100}%`, background: p.color }} className="h-full transition-[width] duration-500" />
      ))}
    </div>
  );
}
