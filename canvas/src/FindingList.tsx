import { useState } from "react";
import { type Finding, type Findings, fixFindings, markFinding, type Results, type Run } from "./api";
import { Prose } from "./Prose";

export const SEVERITY: Record<Finding["severity"], string> = { bug: "Bug", risk: "Risk", suggestion: "Suggestion" };

export function FindingList({ run, findings, onResults, onChange, onOpenFile }: {
  run: Run; findings: Findings; onResults: (results: Results) => void; onChange: (run: Run) => void; onOpenFile: (file: string) => void;
}) {
  const all = findings.items.map((finding, index) => ({ ...finding, index }));
  const open = all.filter(({ status }) => status === "open");
  const dismissed = all.filter(({ status }) => status === "dismissed");
  // Suggestions are a matter of taste, so they are not chosen from the start.
  const [chosen, setChosen] = useState<ReadonlySet<number>>(
    () => new Set(open.filter(({ severity }) => severity !== "suggestion").map(({ index }) => index)),
  );
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const selected = open.filter(({ index }) => chosen.has(index)).map(({ index }) => index);

  const toggle = (index: number) => setChosen((old) => {
    const next = new Set(old);
    if (!next.delete(index)) next.add(index);
    return next;
  });
  const attempt = <T,>(work: Promise<T>, done: (value: T) => void) => {
    setIsBusy(true);
    setError(undefined);
    work.then(done, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };
  const mark = (index: number, status: Finding["status"]) => attempt(markFinding(run.id, index, status), onResults);

  return (
    <>
      <h3>What the review found</h3>
      {findings.problem
        ? <><p className="failed">No second agent has read this code. Its answer could not be used, so look at the changes yourself.</p><details><summary>What went wrong</summary><pre className="reason">{findings.problem}</pre></details></>
        : null}
      {!findings.problem && open.length === 0 && <p className="passed">Nothing left to look at.</p>}
      <ul className="findings">{open.map((finding) => (
        <li key={finding.index} data-severity={finding.severity}>
          <label>
            <input type="checkbox" checked={chosen.has(finding.index)} onChange={() => toggle(finding.index)} />
            <span><b>{SEVERITY[finding.severity]}</b> <Prose text={finding.title} /></span>
          </label>
          <p><Prose text={finding.why} /></p>
          <p><b>Fix:</b> <Prose text={finding.fix} /></p>
          <p className="row">
            <button className="place" onClick={() => onOpenFile(finding.file)}>{finding.file}:{finding.line}</button>
            <button className="action" disabled={isBusy} onClick={() => mark(finding.index, "dismissed")}>Dismiss</button>
          </p>
        </li>
      ))}</ul>
      {open.length > 0 && !run.part?.ticket && (
        <form onSubmit={(event) => { event.preventDefault(); attempt(fixFindings(run.id, selected, note), onChange); }}>
          <label className="field">Anything to add?<textarea rows={2} value={note} onChange={(event) => setNote(event.target.value)} /></label>
          <button className="action primary" disabled={isBusy || selected.length === 0}>
            {selected.length === 0 ? "Choose what to fix" : `Let the agent fix ${selected.length === 1 ? "this one" : `these ${selected.length}`}`}
          </button>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
      {dismissed.length > 0 && (
        <details>
          <summary>{dismissed.length} dismissed</summary>
          <ul>{dismissed.map(({ index, title }) => (
            <li key={index} className="row"><span><Prose text={title} /></span>
              <button className="action" disabled={isBusy} onClick={() => mark(index, "open")}>Bring back</button></li>
          ))}</ul>
        </details>
      )}
    </>
  );
}
