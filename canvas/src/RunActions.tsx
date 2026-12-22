import { useState } from "react";
import { cancelRun, resumeRun, type Run } from "./api";

export function RunActions({ run, onChange }: { run: Run; onChange: (run: Run) => void }) {
  const [message, setMessage] = useState("");
  const [error, setError] = useState<string>();
  const [isSending, setIsSending] = useState(false);
  const { name } = run.state;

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

  if (name === "checking") return null;
  return (
    <div className="actions">
      {name === "queued" || name === "working" ? (
        <button className="action" disabled={isSending} onClick={() => send(() => cancelRun(run.id))}>Stop</button>
      ) : (
        <form onSubmit={(event) => { event.preventDefault(); void send(() => resumeRun(run.id, message)); }}>
          <label htmlFor="message">Tell the agent what to do next</label>
          <textarea id="message" rows={3} required value={message} onChange={(event) => setMessage(event.target.value)} />
          <button className="action" disabled={isSending}>Send to agent</button>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
