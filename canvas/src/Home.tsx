import { useState } from "react";
import { createFeature, type Graph, type Run, say, startTask } from "./api";
import { handOver } from "./attempts";
import type { FeatureStore } from "./design/features";
import { Icon } from "./Icons";
import { titleOf } from "./point";
import { go } from "./route";
import type { Group, Task } from "./tasks";

const MODELS = ["haiku", "sonnet", "opus"];
const HEADS: Record<Exclude<Group, "finished">, string> = { "needs-you": "Needs you", ready: "Ready to review", working: "Agents are working on" };
const FEW = 5;

const WAYS = [
  { key: "build", name: "Build it now", note: "One agent, for something small and clear", button: "Start an agent" },
  { key: "design", name: "Design it first", note: "Claude asks questions and draws it on the map, then several agents build it", button: "Start designing" },
  { key: "try", name: "Try several ways", note: "Several agents, and you keep the best result", button: "Choose the ways" },
] as const;

function Tasks({ tasks }: { tasks: Task[] }) {
  const [showsAll, setShowsAll] = useState(false);
  const shown = showsAll ? tasks : tasks.slice(0, FEW);
  return (
    <>
      <ul className="requests">{shown.map(({ id, title, note, route }) => <li key={id}><button onClick={() => go(route)}><b>{title}</b><small>{note}</small><Icon name="next" /></button></li>)}</ul>
      {tasks.length > shown.length && <p><button className="link" onClick={() => setShowsAll(true)}>Show {tasks.length - shown.length} more</button></p>}
    </>
  );
}

/** Where every visit starts: say what you want, and see what is waiting. */
export function Home({ graph, tasks, store, onStarted }: { graph: Graph | undefined; tasks: Task[] | undefined; store: FeatureStore; onStarted: (run: Run) => void }) {
  const [wish, setWish] = useState("");
  const [way, setWay] = useState<(typeof WAYS)[number]["key"]>("build");
  const [{ model, limit }, setOptions] = useState({ model: "sonnet", limit: 10 });
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  const start = async () => {
    const text = wish.trim();
    if (way === "try") { handOver({ title: titleOf(text), goal: text, blocks: [], picture: undefined }); go({ type: "attempts", id: undefined }); return; }
    if (way === "build") { onStarted(await startTask({ title: titleOf(text), goal: text, options: { model: model || null, budget_usd: limit } })); return; }
    const feature = await createFeature();
    store.replace(await say(feature.id, text, null));
    go({ type: "design", id: feature.id });
  };
  const count = (kind: string) => graph?.nodes.filter((node) => node.kind === kind).length ?? 0;
  const facts = ([["page", "pages"], ["component", "components"], ["endpoint", "endpoints"], ["table", "tables"]] as const).map(([kind, word]) => ({ kind, word, number: count(kind) })).filter(({ number }) => number > 0);
  return (
    <main className="page home">
      <h1>What do you want to change?</h1>
      <form className="wish" onSubmit={(event) => { event.preventDefault(); setIsBusy(true); setError(undefined); start().catch((reason: Error) => setError(reason.message)).finally(() => setIsBusy(false)); }}>
        <textarea
          aria-label="What you want to change" required rows={3} autoFocus placeholder="People can sort the items by date" value={wish} onChange={(event) => setWish(event.target.value)}
          onKeyDown={(event) => { if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) { event.preventDefault(); event.currentTarget.form?.requestSubmit(); } }}
        />
        <fieldset aria-label="How">{WAYS.map(({ key, name, note }) => (
          <label key={key}><input type="radio" name="way" checked={way === key} onChange={() => setWay(key)} /><b>{name}</b><small>{note}</small></label>
        ))}</fieldset>
        <div className="row">
          {way === "build" ? <span className="fine">
            <label>Model <select value={model} onChange={(event) => setOptions({ model: event.target.value, limit })}><option value="">account default</option>{MODELS.map((model) => <option key={model}>{model}</option>)}</select></label>
            <label>Costs at most $<input type="number" required min="0.5" step="0.5" value={limit} onChange={(event) => setOptions({ model, limit: Number(event.target.value) })} /></label>
          </span> : <small className="quiet">{way === "design" ? "You see the cost before the agents start." : "You choose the limit for each on the next page."}</small>}
          <button className="action primary" disabled={isBusy || !wish.trim()}>{isBusy ? "Starting…" : WAYS.find(({ key }) => key === way)?.button}</button>
        </div>
      </form>
      {error && <p role="alert">{error}</p>}
      <p className="quiet">Agents work on a copy. Your own files only change when you accept the result.</p>

      {(["needs-you", "ready", "working"] as const).map((group) => {
        const own = tasks?.filter((task) => task.group === group) ?? [];
        return own.length > 0 && <section key={group} data-group={group}><h2>{HEADS[group]} <b>{own.length}</b></h2><Tasks tasks={own} /></section>;
      })}

      <section>
        <h2>Get to know this project</h2>
        <ul className="requests">
          <li><button onClick={() => go({ type: "repo", view: "architecture", isTour: true })}><b>Take a tour</b><small>Claude explains the important parts on the map</small><Icon name="next" /></button></li>
          <li><button onClick={() => go({ type: "repo", view: "architecture", ask: "" })}><b>Ask a question</b><small>The answer shows on the map and in the code</small><Icon name="next" /></button></li>
          <li><button onClick={() => go({ type: "repo", view: "architecture" })}><b>See how it fits together</b><small>{facts.length > 0 ? facts.map(({ number, word }) => `${number} ${number === 1 ? word.slice(0, -1) : word}`).join(", ") : "From the pages to the data"}</small><Icon name="next" /></button></li>
          <li><button onClick={() => go({ type: "repo", view: "modules", showsHealth: true })}><b>See where the code needs care</b><small>Files that change often, have no tests or are not used</small><Icon name="next" /></button></li>
          <li><button onClick={() => go({ type: "pulls" })}><b>Review code that is already written</b><small>A branch, open changes or a pull request</small><Icon name="next" /></button></li>
        </ul>
      </section>
    </main>
  );
}
