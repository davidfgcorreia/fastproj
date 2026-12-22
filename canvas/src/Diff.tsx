import type { FileDiff, Finding } from "./api";
import { SEVERITY } from "./FindingList";
import { Prose } from "./Prose";

const KINDS: Record<string, string> = { "+": "added", "-": "removed", "@": "hunk" };

/** The lines of a patch, each with its number in the new version of the file. */
function numbered(patch: string) {
  let next = 0;
  return patch.trimEnd().split("\n").map((line) => {
    const start = /^@@ .*?\+(\d+)/.exec(line);
    if (start) next = Number(start[1]);
    const isNew = !start && (line.startsWith("+") || line.startsWith(" "));
    return { line, number: isNew ? next++ : undefined };
  });
}

export function Diff({ diff: { file, patch }, findings }: { diff: FileDiff; findings: Finding[] }) {
  return (
    <figure className="source diff">
      <figcaption><strong>{file}</strong></figcaption>
      <pre tabIndex={0} aria-label={`Changes in ${file}`}>
        {numbered(patch).map(({ line, number }, index) => {
          const sign = line.charAt(0);
          const isMarked = sign === "+" || sign === "-" || sign === " ";
          const here = number === undefined ? [] : findings.filter((finding) => finding.file === file && finding.line === number);
          return [
            <code key={index} className={KINDS[sign]}>
              {isMarked && <i>{sign}</i>}{isMarked ? line.slice(1) : line}{"\n"}
            </code>,
            ...here.map((finding, position) => (
              <aside key={`${index}-${position}`} className="remark" data-severity={finding.severity}>
                <b>{SEVERITY[finding.severity]}</b> <Prose text={finding.title} /><br /><Prose text={finding.why} />
              </aside>
            )),
          ];
        })}
      </pre>
    </figure>
  );
}
