import { useState } from "react";
import { cancelRun, checkRun, resumeRun, type Run } from "./api";
import { isInProgress } from "./states";

export function RunActions({ run, onChange }: { run: Run; onChange: (run: Run) => void }) {
  const [message, setMessage] = useState("");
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
            <button className="action" disabled={isSending}>Send to agent</button>
            <button type="button" className="action" disabled={isSending} onClick={() => send(() => checkRun(run.id))}>Check again</button>
          </p>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
