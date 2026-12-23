import { useState } from "react";
import { cancelRun, checkRun, resumeRun, type Run } from "./api";
import { isInProgress } from "./states";

export function RunActions({ run, wish = "", onChange }: { run: Run; /** What to begin the message with. */ wish?: string; onChange: (run: Run) => void }) {
  const [message, setMessage] = useState(wish);
  const [error, setError] = useState<string>();
  const [isSending, setIsSending] = useState(false);

  const send = async (action: () => Promise<Run>) => {
    setIsSending(true);
    setError(undefined);
    try {
      onChange(await action());
      setMessage("");
    } catch (reason) {
      setError((reason as Error).message);
    }
    setIsSending(false);
  };

  return (
    <div className="actions">
      {isInProgress(run) ? (
        <button className="action" disabled={isSending} onClick={() => send(() => cancelRun(run.id))}>Stop</button>
      ) : (
        <form onSubmit={(event) => { event.preventDefault(); void send(() => resumeRun(run.id, message)); }}>
          <label htmlFor="message">Tell the agent what to do next</label>
          <textarea id="message" rows={3} required value={message} onChange={(event) => setMessage(event.target.value)} />
          <p className="row">
            <button className="action primary" disabled={isSending}>Send to the agent</button>
            <button type="button" className="action" title="Runs the checks and the review again. Usually less than a dollar." disabled={isSending} onClick={() => send(() => checkRun(run.id))}>Only check again</button>
          </p>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
