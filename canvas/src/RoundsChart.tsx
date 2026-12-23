import { useState } from "react";
import type { RoundPoint } from "./attempts";

const [WIDTH, HEIGHT] = [720, 190];
const PAD = { left: 16, right: 64, top: 30, bottom: 30 };
const short = (value: number) => value.toLocaleString("en", { maximumSignificantDigits: 4 });

/** The number after each round. The line follows the best so far, and hollow points did not make it better. */
export function RoundsChart({ points, target }: { points: RoundPoint[]; target: number | null }) {
  const [at, setAt] = useState<number>();
  const all = [...points.map(({ value }) => value), ...(target === null ? [] : [target])];
  const [low, high] = [Math.min(...all), Math.max(...all)];
  const x = (index: number) => PAD.left + (index / Math.max(1, points.length - 1)) * (WIDTH - PAD.left - PAD.right);
  const y = (value: number) => PAD.top + (high === low ? 0.5 : (high - value) / (high - low)) * (HEIGHT - PAD.top - PAD.bottom);
  const best = points.findLastIndex(({ isBetter }) => isBetter);
  const line = points.map(({ best }, index) => (index === 0 ? `M${x(0)} ${y(best)}` : `H${x(index)}V${y(best)}`)).join("");
  const shown = at === undefined ? undefined : points[at];
  return (
    <figure className="rounds">
      <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="img" aria-label={`The number went from ${short(points[0]?.value ?? 0)} to ${short(points[best]?.value ?? 0)}. The table below has every round.`} onMouseLeave={() => setAt(undefined)}>
        {target !== null && <g className="goal"><line x1={PAD.left} x2={WIDTH - PAD.right} y1={y(target)} y2={y(target)} /><text x={WIDTH - PAD.right + 8} y={y(target) + 4}>goal</text></g>}
        <path d={line} />
        {points.map(({ round, value, isBetter }, index) => (
          <g key={round} data-better={isBetter}>
            <circle cx={x(index)} cy={y(value)} r="5" />
            <text x={x(index)} y={HEIGHT - 8} textAnchor={index === 0 ? "start" : "middle"}>{round === 0 ? "Before" : round}</text>
            {(index === 0 || index === best) && <text className="value" x={x(index) + (index === 0 ? 0 : 10)} y={y(value) - 12}>{short(value)}</text>}
            <rect x={x(index) - 24} y="0" width="48" height={HEIGHT} onMouseEnter={() => setAt(index)} />
          </g>
        ))}
      </svg>
      {shown && at !== undefined && <div className="tip" style={{ left: `${(x(at) / WIDTH) * 100}%`, top: `${(y(shown.value) / HEIGHT) * 100}%` }}><b>{short(shown.value)}</b> {shown.round === 0 ? "before" : `round ${shown.round}${shown.isBetter ? "" : ", not better"}`}</div>}
    </figure>
  );
}
