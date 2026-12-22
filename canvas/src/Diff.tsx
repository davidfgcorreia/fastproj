import { useState } from "react";
import type { FileDiff, Finding } from "./api";
import { SEVERITY } from "./FindingList";
import type { Notes } from "./notes";
import { Prose } from "./Prose";

const KINDS: Record<string, string> = { "+": "added", "-": "removed", "@": "hunk" };

type Line = { line: string; number: number | undefined; next: number };

/** The lines of a patch, each with its number in the new version of the file. */
function numbered(patch: string): Line[] {
  let next = 0;
  return patch.trimEnd().split("\n").map((line) => {
    const start = /^@@ .*?\+(\d+)/.exec(line);
    if (start) next = Number(start[1]);
    const isNew = !start && (line.startsWith("+") || line.startsWith(" "));
    return { line, next, number: isNew ? next++ : undefined };
  });
}

function NoteForm({ onAdd, onCancel }: { onAdd: (text: string) => void; onCancel: () => void }) {
  const [text, setText] = useState("");
  return (
    <form className="remark" onSubmit={(event) => { event.preventDefault(); onAdd(text); }}>
      <textarea
        autoFocus rows={3} required aria-label="Your comment" value={text} onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") onCancel();
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && text.trim()) onAdd(text);
        }}
      />
      <p className="row">
        <button className="action primary" disabled={!text.trim()}>Add</button>
        <button type="button" className="action" onClick={onCancel}>Cancel</button>
      </p>
    </form>
  );
}

/** With `notes`, the user can comment on each line. */
export function Diff({ diff: { file, patch }, findings, notes }: { diff: FileDiff; findings: Finding[]; notes: Notes | undefined }) {
  const [writing, setWriting] = useState<number>();
  return (
    <figure className="source diff">
      <figcaption><strong>{file}</strong></figcaption>
      <pre tabIndex={0} aria-label={`Changes in ${file}`}>
        {numbered(patch).map(({ line, number, next }, index) => {
          const sign = line.charAt(0);
          const isMarked = sign === "+" || sign === "-" || sign === " ";
          const here = number === undefined ? [] : findings.filter((finding) => finding.file === file && finding.line === number);
          const mine = notes?.items.filter((note) => note.file === file && note.line === next && note.code === line) ?? [];
          return [
            <code key={index} className={KINDS[sign]}>
              {isMarked && (notes
                ? <button className="sign" aria-label={`Comment on line ${next}`} onClick={() => setWriting(index)}>{sign}</button>
                : <i>{sign}</i>)}
              {isMarked ? line.slice(1) : line}{"\n"}
            </code>,
            ...here.map((finding, position) => (
              <aside key={`${index}-${position}`} className="remark" data-severity={finding.severity}>
                <b>{SEVERITY[finding.severity]}</b> <Prose text={finding.title} /><br /><Prose text={finding.why} />
              </aside>
            )),
            ...mine.map((note) => (
              <aside key={note.id} className="remark">
                <b>You</b> {note.text} <button className="action" onClick={() => notes?.remove(note.id)}>Remove</button>
              </aside>
            )),
            notes && writing === index && (
              <NoteForm
                key={`${index}-new`} onCancel={() => setWriting(undefined)}
                onAdd={(text) => { notes.add({ file, line: next, code: line, text }); setWriting(undefined); }}
              />
            ),
          ];
        })}
      </pre>
    </figure>
  );
}
