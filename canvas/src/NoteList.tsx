import { useState } from "react";
import { resumeRun, type Run } from "./api";
import { instruction, type Notes } from "./notes";

/** The comments that the user wrote in the diffs, to send them together. */
export function NoteList({ run, notes, onChange, onOpenFile }: {
  run: Run; notes: Notes; onChange: (run: Run) => void; onOpenFile: (file: string) => void;
}) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const { items, remove, clear } = notes;
  if (items.length === 0) return null;
  function send() {
    setIsBusy(true);
    setError(undefined);
    resumeRun(run.id, instruction(items))
      .then((run) => { clear(items); onChange(run); }, (reason: Error) => setError(reason.message))
      .finally(() => setIsBusy(false));
  }
  return (
    <>
      <h3>Your comments</h3>
      <ul className="findings">{items.map(({ id, file, line, text }) => (
        <li key={id}>
          <p>{text}</p>
          <p className="row">
            <button className="place" onClick={() => onOpenFile(file)}>{file}:{line}</button>
            <button className="action" onClick={() => remove(id)}>Remove</button>
          </p>
        </li>
      ))}</ul>
      <button className="action primary" disabled={isBusy} onClick={send}>
        {isBusy ? "Sending…" : `Send ${items.length === 1 ? "this comment" : `these ${items.length} comments`} to the agent`}
      </button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
