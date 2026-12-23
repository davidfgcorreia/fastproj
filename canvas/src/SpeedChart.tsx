import { useState } from "react";
import { ms } from "./Numbers";
import type { SpeedDot } from "./speeds";

const [WIDTH, HEIGHT] = [720, 190];
const PAD = { left: 56, right: 24, top: 24, bottom: 28 };
const HIT = 44;

/** A step that is easy to read, for about three lines. */
function stepFor(most: number) {
  const rough = most / 3;
  const size = 10 ** Math.floor(Math.log10(rough));
  return [1, 2, 5, 10].map((factor) => factor * size).find((step) => step >= rough) ?? size * 10;
}

/** Until one page shows, in each commit that was measured. The thin lines go from the fastest to the slowest load. */
export function SpeedChart({ page, dots, isLatest }: { page: string; dots: SpeedDot[]; /** Whether the newest dot is the last commit. */ isLatest: boolean }) {
  const [at, setAt] = useState<number>();
  const [first, last] = [dots[0], dots.at(-1)];
  if (!first || !last) return null;
  const step = stepFor(Math.max(...dots.map(({ range }) => range[1]), 1));
  const top = Math.ceil(Math.max(...dots.map(({ range }) => range[1])) / step) * step;
  const x = (place: number) => PAD.left + (last.place === first.place ? 0.5 : (place - first.place) / (last.place - first.place)) * (WIDTH - PAD.left - PAD.right);
  const y = (value: number) => PAD.top + (1 - value / top) * (HEIGHT - PAD.top - PAD.bottom);
  const lines = Array.from({ length: Math.round(top / step) + 1 }, (_, index) => index * step);
  const shown = at === undefined ? undefined : dots[at];
  return (
    <figure className="rounds speeds">
      <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="img" aria-label={`${page} took ${ms(first.shown)} in the oldest commit and ${ms(last.shown)} in the newest. The table below has every commit.`} onMouseLeave={() => setAt(undefined)}>
        {lines.map((value) => <g key={value} className="grid"><line x1={PAD.left} x2={WIDTH - PAD.right} y1={y(value)} y2={y(value)} /><text x={PAD.left - 10} y={y(value) + 4} textAnchor="end">{ms(value)}</text></g>)}
        <path d={dots.map(({ place, shown }, index) => `${index ? "L" : "M"}${x(place)} ${y(shown)}`).join("")} />
        {dots.map(({ id, place, shown, range }, index) => (
          <g key={id} data-better="true">
            <line className="range" x1={x(place)} x2={x(place)} y1={y(range[0])} y2={y(range[1])} />
            <circle cx={x(place)} cy={y(shown)} r="5" />
            <rect x={x(place) - HIT / 2} y="0" width={HIT} height={HEIGHT} onMouseEnter={() => setAt(index)} />
          </g>
        ))}
        <text x={PAD.left} y={HEIGHT - 6}>Older</text><text x={WIDTH - PAD.right} y={HEIGHT - 6} textAnchor="end">{isLatest ? "Your last commit" : "Newer"}</text>
      </svg>
      {shown && <div className="tip" style={{ left: `${Math.min(80, Math.max(20, (x(shown.place) / WIDTH) * 100))}%`, top: `${(y(shown.shown) / HEIGHT) * 100}%` }}><b>{ms(shown.shown)}</b> {shown.subject}</div>}
    </figure>
  );
}
