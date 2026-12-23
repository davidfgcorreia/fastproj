import { useState } from "react";
import { optimise, type Run } from "./api";

const MODELS = ["haiku", "sonnet", "opus"];

/** Starts agents that improve one number, one after the other. */
export function RoundsForm({ onStarted }: { onStarted: (runs: Run[]) => void }) {
  const [task, setTask] = useState({ title: "", goal: "", model: "sonnet", limit: 5 });
  const [measure, setMeasure] = useState({ command: "", isLower: true, target: "" });
  const [rounds, setRounds] = useState(5);
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      setIsBusy(true);
      setError(undefined);
      optimise(
        { title: task.title, goal: task.goal, options: { model: task.model || null, budget_usd: task.limit } },
        { command: measure.command, is_lower_better: measure.isLower, target: measure.target === "" ? null : Number(measure.target) }, rounds,
      ).then((run) => onStarted([run]), (reason: Error) => { setError(reason.message); setIsBusy(false); });
    }}>
      <label className="field">What should get better<input required placeholder="The items page loads faster" value={task.title} onChange={(event) => setTask({ ...task, title: event.target.value })} /></label>
      <label className="field">Anything the agents should know (optional)<textarea rows={3} value={task.goal} onChange={(event) => setTask({ ...task, goal: event.target.value })} /></label>
      <label className="field">Command that prints the number<input required className="code" placeholder="npm run --silent bench" value={measure.command} onChange={(event) => setMeasure({ ...measure, command: event.target.value })} />
        <small>It runs three times in the top folder of the project, without network. The last number it prints counts.</small></label>
      <div className="pair">
        <label className="field">Better is<select value={measure.isLower ? "lower" : "higher"} onChange={(event) => setMeasure({ ...measure, isLower: event.target.value === "lower" })}><option>lower</option><option>higher</option></select></label>
        <label className="field">Stop when it reaches (optional)<input type="number" step="any" value={measure.target} onChange={(event) => setMeasure({ ...measure, target: event.target.value })} /></label>
        <label className="field">Rounds at most<input type="number" required min="1" max="10" value={rounds} onChange={(event) => setRounds(Number(event.target.value))} /></label>
        <label className="field">Limit for each round, in dollars<input type="number" required min="0.5" step="0.5" value={task.limit} onChange={(event) => setTask({ ...task, limit: Number(event.target.value) })} /></label>
        <label className="field">Model<select value={task.model} onChange={(event) => setTask({ ...task, model: event.target.value })}><option value="">Your account's default</option>{MODELS.map((model) => <option key={model}>{model}</option>)}</select></label>
      </div>
      {error && <p role="alert">{error}</p>}
      <p className="row left"><button className="action primary" disabled={isBusy}>{isBusy ? "Making the copy…" : "Start the first round"}</button><small className="quiet">All rounds together cost at most ${(rounds * task.limit).toFixed(2)}, plus a review of each. It stops early when two rounds in a row find nothing.</small></p>
    </form>
  );
}
