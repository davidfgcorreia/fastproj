import { useState } from "react";
import { findWays, type Run, startAttempts } from "./api";
import { forgetDraft, handedOver } from "./attempts";

const MODELS = ["haiku", "sonnet", "opus"];
const MOST = 4;

/** Starts several agents on the same task. */
export function AttemptsForm({ onStarted }: { onStarted: (runs: Run[]) => void }) {
  const [given] = useState(handedOver);
  const [task, setTask] = useState({ title: given?.title ?? "", goal: given?.goal ?? "", limit: 10 });
  const [ways, setWays] = useState([{ text: "", model: "sonnet" }, { text: "", model: "sonnet" }]);
  const [isMeasured, setIsMeasured] = useState(false);
  const [measure, setMeasure] = useState({ command: "", isLower: true, target: "" });
  const [busy, setBusy] = useState<"finding" | "starting">();
  const [note, setNote] = useState<string>();
  const [error, setError] = useState<string>();
  const setWay = (index: number, change: Partial<(typeof ways)[number]>) => setWays((old) => old.map((way, other) => (other === index ? { ...way, ...change } : way)));
  const fail = (reason: Error) => { setError(reason.message); setBusy(undefined); };
  const suggest = () => {
    setBusy("finding");
    setError(undefined);
    findWays(`${task.title}\n\n${task.goal}`, isMeasured ? measure.command : null, ways.length).then(({ ways: found, cost_usd }) => {
      setWays((old) => old.map((way, index) => ({ ...way, text: found[index] ?? way.text })));
      setNote(`Claude suggested these for $${cost_usd.toFixed(2)}. Change them as you like.`);
      setBusy(undefined);
    }, fail);
  };
  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      setBusy("starting");
      setError(undefined);
      startAttempts(
        { title: task.title, goal: task.goal, blocks: given?.blocks, picture: given?.picture, options: { model: null, budget_usd: task.limit } },
        ways.map(({ text, model }) => ({ text, model: model || null })),
        isMeasured ? { command: measure.command, is_lower_better: measure.isLower, target: measure.target === "" ? null : Number(measure.target) } : null,
      ).then((runs) => { forgetDraft(); onStarted(runs); }, fail);
    }}>
      <label className="field">Title<input required value={task.title} onChange={(event) => setTask({ ...task, title: event.target.value })} /></label>
      <label className="field">What to do<textarea required rows={5} value={task.goal} onChange={(event) => setTask({ ...task, goal: event.target.value })} /></label>
      {given?.picture && <p className="quiet">The picture of what you clicked goes with it.</p>}
      <h2>What to compare</h2>
      <p className="quiet">You always see the demo, the speed of the pages, the problems found, the size of the change and the cost of each one.</p>
      <label className="check"><input type="checkbox" checked={isMeasured} onChange={(event) => setIsMeasured(event.target.checked)} /> Improve a number as well</label>
      {isMeasured && <>
        <label className="field">Command that prints the number<input required className="code" placeholder="npm run --silent bench" value={measure.command} onChange={(event) => setMeasure({ ...measure, command: event.target.value })} />
          <small>It runs in the top folder of the project, without network. The last number it prints counts. An agent goes on until the number is clearly better.</small></label>
        <div className="pair">
          <label className="field">Better is<select value={measure.isLower ? "lower" : "higher"} onChange={(event) => setMeasure({ ...measure, isLower: event.target.value === "lower" })}><option>lower</option><option>higher</option></select></label>
          <label className="field">Good enough at (optional)<input type="number" step="any" value={measure.target} onChange={(event) => setMeasure({ ...measure, target: event.target.value })} /></label>
        </div>
      </>}
      <h2>The ways</h2>
      <p className="quiet">One agent for each. Leave a way empty to let its agent decide, for example to compare two models.</p>
      <p className="row left"><button type="button" className="action" disabled={busy !== undefined || !task.goal.trim()} onClick={suggest}>{busy === "finding" ? "Reading the code…" : "Let Claude suggest the ways"}</button>{note && <small role="status">{note}</small>}</p>
      <ol className="ways">{ways.map(({ text, model }, index) => (
        <li key={index}>
          <label className="field">Way {index + 1}<textarea rows={2} value={text} onChange={(event) => setWay(index, { text: event.target.value })} /></label>
          <label className="field">Model<select value={model} onChange={(event) => setWay(index, { model: event.target.value })}><option value="">Your account's default</option>{MODELS.map((model) => <option key={model}>{model}</option>)}</select></label>
          {ways.length > 2 && <button type="button" className="action" aria-label={`Remove way ${index + 1}`} onClick={() => setWays(ways.filter((_, other) => other !== index))}>Remove</button>}
        </li>
      ))}</ol>
      {ways.length < MOST && <p><button type="button" className="action" onClick={() => setWays([...ways, { text: "", model: "sonnet" }])}>Add a way</button></p>}
      <label className="field narrow">Limit for each, in dollars<input type="number" required min="0.5" step="0.5" value={task.limit} onChange={(event) => setTask({ ...task, limit: Number(event.target.value) })} /></label>
      {error && <p role="alert">{error}</p>}
      <p className="row left"><button className="action primary" disabled={busy !== undefined}>{busy === "starting" ? "Making the copies…" : `Start ${ways.length} agents`}</button><small className="quiet">Together at most ${(ways.length * task.limit).toFixed(2)}, plus a review of each.</small></p>
    </form>
  );
}
