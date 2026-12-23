import { useEffect, useMemo, useState } from "react";
import { createFeature, type Graph, type Run, say, startTask } from "./api";
import { handOver } from "./attempts";
import type { FeatureStore } from "./design/features";
import { useGallery } from "./gallery";
import { Icon } from "./Icons";
import { learn, type Lesson, useLearned } from "./learned";
import { titleOf } from "./point";
import { go, type Route } from "./route";
import { Scene, type SceneName } from "./Scene";
import { TaskCard } from "./TaskCard";
import type { Group, Task } from "./tasks";

const MODELS = [["haiku", "Haiku, fast and cheap"], ["sonnet", "Sonnet, for most work"], ["opus", "Opus, for hard work"]] as const;
const HEADS: Record<Exclude<Group, "finished">, string> = { "needs-you": "Waiting for you", ready: "Ready to accept", working: "Agents at work" };
const FEW = 5;
const [WISH, MODEL, LIMIT] = ["fastproj-wish", "fastproj-model", "fastproj-limit"];

const WAYS: { key: "build" | "design" | "try"; scene: SceneName; name: string; note: string; button: string }[] = [
  { key: "build", scene: "build", name: "Build it now", note: "One agent starts right away. For something small and clear.", button: "Start an agent" },
  { key: "design", scene: "design", name: "Design it first", note: "Claude asks questions and draws it on your map. Then a team builds it.", button: "Start designing" },
  { key: "try", scene: "ways", name: "Compare ways", note: "Several agents try it differently. You keep the best one.", button: "Choose the ways" },
];

function Tasks({ group, tasks }: { group: Exclude<Group, "finished">; tasks: Task[] }) {
  const [showsAll, setShowsAll] = useState(false);
  if (tasks.length === 0) return null;
  const shown = showsAll ? tasks : tasks.slice(0, FEW);
  return (
    <section data-group={group}>
      <h2>{HEADS[group]} <b>{tasks.length}</b></h2>
      <ul className="task-cards">{shown.map((task, index) => <TaskCard key={task.id} task={task} isSmall={index > 0} />)}</ul>
      {tasks.length > shown.length && <p><button className="action" onClick={() => setShowsAll(true)}>Show {tasks.length - shown.length} more</button></p>}
    </section>
  );
}

/** Real screens of the user's own app. Each one leads to its place on the map. */
function YourApp({ graph }: { graph: Graph }) {
  const { drawn, gallery } = useGallery(false);
  const pages = graph.nodes.filter((node) => node.kind === "page");
  const pictured = pages.filter(({ id }) => drawn.has(id));
  const facts = ([["page", "page"], ["component", "component"], ["endpoint", "endpoint"], ["table", "table"]] as const)
    .map(([kind, word]) => ({ kind, word, number: graph.nodes.filter((node) => node.kind === kind).length })).filter(({ number }) => number > 0);
  if (facts.length === 0) return null;
  return (
    <section className="your-app">
      <h2>Your app</h2>
      <ul className="facts">{facts.map(({ kind, word, number }) => <li key={kind} data-kind={kind}><b>{number}</b> {word}{number === 1 ? "" : "s"}</li>)}</ul>
      {pictured.length > 0 ? (
        <ul className="screens">{pictured.map(({ id, label }) => (
          <li key={id}><button title={`Show ${label} on the map`} onClick={() => go({ type: "repo", view: "architecture", block: id })}><img src={drawn.get(id)?.url} alt={`${label} in your app`} /><span>{label}</span></button></li>
        ))}</ul>
      ) : pages.length > 0 && gallery && !gallery.can_run && (
        <div className="invite"><Scene name="setup" /><div><b>See your real screens here and on the map</b><p>fastproj has to know how your app starts. Claude can find that out from your code.</p><button className="action primary" onClick={() => go({ type: "setup" })}>Set it up</button></div></div>
      )}
      <p className="row left"><button className="action" onClick={() => go({ type: "repo", view: "architecture" })}><Icon name="map" />Open the map</button><button className="action" onClick={() => go({ type: "repo", view: "modules" })}><Icon name="health" />Find risky code</button></p>
    </section>
  );
}

/** What to try first, in the order in which it makes sense. */
function FirstSteps({ graph, tasks }: { graph: Graph | undefined; tasks: Task[] | undefined }) {
  const learned = useLearned();
  const built = tasks?.find(({ run }) => run && !run.source);
  const steps: { lesson: Lesson; name: string; note: string; action: string; to?: Route; isDone?: boolean }[] = [
    { lesson: "example", name: "See how one page of your app works", note: "From the screen to the database, in about a minute. Free.", action: "Show me", to: { type: "repo", view: "architecture", isExample: true } },
    { lesson: "asked", name: "Ask something about the code", note: "The answer lights up on the map, with the lines that prove it.", action: "Ask", to: { type: "repo", view: "architecture", ask: "" } },
    { lesson: "started", name: "Let an agent change something small", note: "Write it in the box above. It works on a copy, so nothing can break.", action: "Write it", isDone: built !== undefined },
    { lesson: "looked", name: "See what it made", note: "Before and after, with the real page running.", action: "Look", to: built?.route },
    { lesson: "kept", name: "Keep it", note: "Accept puts the change into your branch.", action: "Look", to: built?.route, isDone: tasks?.some(({ run }) => run?.is_merged && !run.source) },
  ];
  const isDone = ({ lesson, isDone }: (typeof steps)[number]) => isDone || learned.has(lesson);
  const done = steps.filter(isDone).length;
  if (!graph || !tasks || learned.has("hidden") || done === steps.length) return null;
  const next = steps.find((step) => !isDone(step));
  return (
    <section className="first-steps">
      <div className="head"><h2>First steps</h2><span className="steps" role="img" aria-label={`${done} of ${steps.length} done`}>{steps.map((step) => <i key={step.lesson} data-done={isDone(step)} />)}</span><button className="link" onClick={() => learn("hidden")}>Hide</button></div>
      <ol>{steps.map((step) => (
        <li key={step.lesson} data-done={isDone(step)} data-next={step === next}>
          <i>{isDone(step) && <Icon name="done" />}</i>
          <span><b>{step.name}</b>{step === next && <small>{step.note}</small>}</span>
          {!isDone(step) && (step.to || step.lesson === "started") && <button className={`action${step === next ? " primary" : ""}`} aria-label={`${step.action}: ${step.name}`} onClick={() => { if (step.to) go(step.to); else document.querySelector<HTMLTextAreaElement>(".wish textarea")?.focus(); }}>{step.action}</button>}
        </li>
      ))}</ol>
    </section>
  );
}

/** Ideas that fit the user's own app. */
function ideasFor(graph: Graph | undefined): string[] {
  const table = graph?.nodes.filter(({ kind }) => kind === "table").map(({ label }) => label.split(".").at(-1) ?? label).find((name) => !/user|session|token|account|migration/i.test(name));
  const things = table ? `${table.toLowerCase().replace(/_/g, " ")}s`.replace(/ss$/, "s").replace(/ys$/, "ies") : undefined;
  return things ? [`Search the ${things} by name`, `Show a friendly message when there are no ${things} yet`, `Download the ${things} as a CSV file`] : ["Show a friendly page when an address does not exist", "Remember dark mode between visits"];
}

/** Where every visit starts: say what you want, and see what is waiting. */
export function Home({ graph, tasks, store, onStarted }: { graph: Graph | undefined; tasks: Task[] | undefined; store: FeatureStore; onStarted: (run: Run) => void }) {
  // What was typed is still there after a look at another page.
  const [wish, setWish] = useState(() => sessionStorage.getItem(WISH) ?? "");
  useEffect(() => sessionStorage.setItem(WISH, wish), [wish]);
  const [way, setWay] = useState<(typeof WAYS)[number]["key"]>("build");
  const [{ model, limit }, setOptions] = useState(() => ({ model: localStorage.getItem(MODEL) ?? "sonnet", limit: Number(localStorage.getItem(LIMIT)) || 10 }));
  useEffect(() => { localStorage.setItem(MODEL, model); if (limit > 0) localStorage.setItem(LIMIT, String(limit)); }, [model, limit]);
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  const ideas = useMemo(() => ideasFor(graph), [graph]);
  const start = async () => {
    const text = wish.trim();
    if (way === "try") { handOver({ title: titleOf(text), goal: text, blocks: [], picture: undefined }); go({ type: "attempts", id: undefined }); return; }
    if (way === "build") { const run = await startTask({ title: titleOf(text), goal: text, options: { model: model || null, budget_usd: limit } }); sessionStorage.removeItem(WISH); onStarted(run); return; }
    const feature = await createFeature();
    store.replace(await say(feature.id, text, null));
    sessionStorage.removeItem(WISH);
    go({ type: "design", id: feature.id });
  };
  const of = (group: Group) => tasks?.filter((task) => task.group === group) ?? [];
  // What is done waits for a decision, and that comes before learning.
  const isWaiting = of("needs-you").length + of("ready").length > 1;
  const firstSteps = <FirstSteps graph={graph} tasks={tasks} />;
  return (
    <main className="page home">
      <h1>What do you want to change?</h1>
      <form className="wish" onSubmit={(event) => { event.preventDefault(); setIsBusy(true); setError(undefined); start().catch((reason: Error) => setError(reason.message)).finally(() => setIsBusy(false)); }}>
        <textarea
          aria-label="What you want to change" required rows={2} autoFocus placeholder="Say it in your own words" value={wish} onChange={(event) => setWish(event.target.value)}
          onKeyDown={(event) => { if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) { event.preventDefault(); event.currentTarget.form?.requestSubmit(); } }}
        />
        {!wish && <p className="ideas"><span>For example</span>{ideas.map((idea) => <button key={idea} type="button" onClick={(event) => { setWish(idea); event.currentTarget.form?.querySelector("textarea")?.focus(); }}>{idea}</button>)}</p>}
        <fieldset aria-label="How">{WAYS.map(({ key, scene, name, note }) => (
          <label key={key}><input type="radio" name="way" checked={way === key} onChange={() => setWay(key)} /><Scene name={scene} /><b>{name}</b><small>{note}</small></label>
        ))}</fieldset>
        <div className="row">
          {way === "build" ? <span className="fine">
            <label>Model <select value={model} onChange={(event) => setOptions({ model: event.target.value, limit })}><option value="">Your account's default</option>{MODELS.map(([model, words]) => <option key={model} value={model}>{words}</option>)}</select></label>
            <label title="The agent stops when it has spent this much. Most small changes cost less than a dollar.">Stops at $<input type="number" required min="0.5" step="0.5" value={limit} onChange={(event) => setOptions({ model, limit: Number(event.target.value) })} /></label>
          </span> : <small className="quiet">{way === "design" ? "You see the plan and its cost before any agent starts." : "You choose the limit for each on the next page."}</small>}
          <button className="action primary large" disabled={isBusy || !wish.trim()}><Icon name={way === "design" ? "design" : way === "try" ? "attempts" : "sparkle"} />{isBusy ? "Starting…" : WAYS.find(({ key }) => key === way)?.button}</button>
        </div>
      </form>
      {error && <p role="alert">{error}</p>}
      <p className="quiet safe">Agents work on a copy. Your own files only change when you accept the result.</p>

      {!isWaiting && firstSteps}
      <Tasks group="working" tasks={of("working")} />
      <Tasks group="needs-you" tasks={of("needs-you")} />
      <Tasks group="ready" tasks={of("ready")} />
      {isWaiting && firstSteps}
      {graph && <YourApp graph={graph} />}
    </main>
  );
}
