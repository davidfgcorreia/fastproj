import type { FileDiff } from "./api";

const KINDS: Record<string, string> = { "+": "added", "-": "removed", "@": "hunk" };

export function Diff({ diff: { file, patch } }: { diff: FileDiff }) {
  return (
    <figure className="source diff">
      <figcaption><strong>{file}</strong></figcaption>
      <pre tabIndex={0} aria-label={`Changes in ${file}`}>
        {patch.trimEnd().split("\n").map((line, index) => {
          const sign = line.charAt(0);
          const isMarked = sign === "+" || sign === "-" || sign === " ";
          return (
            <code key={index} className={KINDS[sign]}>
              {isMarked && <i>{sign}</i>}{isMarked ? line.slice(1) : line}{"\n"}
            </code>
          );
        })}
      </pre>
    </figure>
  );
}
