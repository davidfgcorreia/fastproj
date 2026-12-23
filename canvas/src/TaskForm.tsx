import { useState } from "react";
import { type Run, startTask, type Task } from "./api";
import { handOver } from "./attempts";
import { go } from "./route";

const MODELS = ["haiku", "sonnet", "opus"];

/** Something small for one agent. The user reads and changes it before it starts. */
export function TaskForm({ title, goal, blocks, testsFor, promises, onStarted, onCancel }: { title: string; goal: string; blocks?: Task["blocks"]; /** Makes it a task that only writes tests. */ testsFor?: string[]; /** What the agent has to prove. */ promises?: string[]; onStarted: (run: Run) => void; onCancel: () => void }) {
  const [draft, setDraft] = useState({ title, goal, model: "sonnet", limit: 10 });
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const set = (change: Partial<typeof draft>) => setDraft((old) => ({ ...old, ...change }));
  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      setIsBusy(true);
      setError(undefined);
      startTask({ title: draft.title, goal: draft.goal, blocks, options: { model: draft.model || null, budget_usd: draft.limit, tests_for: testsFor, promises } })
        .then(onStarted, (reason: Error) => { setError(reason.message); setIsBusy(false); });
    }}>
      <label className="field">Title<input required value={draft.title} onChange={(event) => set({ title: event.target.value })} /></label>
      <label className="field">What to do<textarea required rows={9} value={draft.goal} onChange={(event) => set({ goal: event.target.value })} /></label>
      <div className="pair">
        <label className="field">Model<select value={draft.model} onChange={(event) => set({ model: event.target.value })}>
          <option value="">Your account's default</option>{MODELS.map((model) => <option key={model}>{model}</option>)}
        </select></label>
        <label className="field">Limit in dollars<input type="number" required min="0.5" step="0.5" value={draft.limit} onChange={(event) => set({ limit: Number(event.target.value) })} /></label>
      </div>
      <p className="quiet">The agent works on a copy of your last commit. You review its work before anything is merged.{testsFor && " fastproj makes small mistakes in the code to see whether the new tests notice them, and sends the agent back when they do not."}{promises && " A prover checks what is promised for every input, and the agent goes back when it does not hold."}</p>
      {error && <p role="alert">{error}</p>}
      <p className="row left"><button className="action primary" disabled={isBusy}>{isBusy ? "Starting…" : "Start an agent"}</button>{!testsFor && !promises && <button type="button" className="action" onClick={() => { handOver({ title: draft.title, goal: draft.goal, blocks }); go({ type: "attempts", id: undefined }); }}>Try several ways</button>}<button type="button" className="action" onClick={onCancel}>Cancel</button></p>
    </form>
  );
}
