import { useEffect, useMemo, useState } from "react";
import { fetchNet, fetchRules, type Net, type Run, type Stop } from "./api";
import { ago } from "./ago";
import { Icon } from "./Icons";
import { Intro } from "./Intro";
import { NetTabs } from "./NetTabs";
import { countOf, GUARDS, type Hole, holesIn, kindOf, OWN } from "./net";
import { go } from "./route";
import { TaskForm } from "./TaskForm";
import { plainCheck } from "./verdict";

const FIRST = 5;
const where = (dir: string) => dir || "the top folder";
const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

function Stopped({ stop: { run, title, at, by, times, said } }: { stop: Stop }) {
  const isReview = by.kind === "review";
  return (
    <li>
      <details>
        <summary>
          <Icon name={isReview ? "reached" : "problem"} />
          <span><b>{isReview ? by.name : plainCheck({ name: by.name })}</b><small>{isReview ? "Found by the reviewer" : times > 1 ? `Sent back ${times} times` : "Sent back to the agent"} in “{title}”, {ago(at)}</small></span>
        </summary>
        {isReview ? <p>{said}</p> : <pre className="log">{said}</pre>}
        <p><button className="action" onClick={() => go({ type: "run", id: run })}>Open the task</button></p>
      </details>
    </li>
  );
}

function Stops({ stops, tasks }: { stops: Stop[]; tasks: number }) {
  const [showsAll, setShowsAll] = useState(false);
  if (stops.length === 0) return (
    <p className="quiet">{tasks === 0 ? "No task was checked yet. What goes wrong in the first one shows here." : `${plural(tasks, "task")} went through, and nothing had to be stopped.`}</p>
  );
  return (
    <>
      <ul className="requests stops">{(showsAll ? stops : stops.slice(0, FIRST)).map((stop) => <Stopped key={`${stop.run} ${stop.by.kind} ${stop.by.name}`} stop={stop} />)}</ul>
      {!showsAll && stops.length > FIRST && <p><button className="action" onClick={() => setShowsAll(true)}>Show {stops.length - FIRST} more</button></p>}
    </>
  );
}

const MISSING = { tests: "has no tests of its own, so what breaks here can go unnoticed", style: "has no command that checks the code style" };
const goalFor = ({ dir, missing }: Hole) => missing.includes("tests")
  ? `${where(dir)} has no command that runs tests. Set one up the way this project tests its other parts, or with the usual tool for its language when there is none. It has to run with the \`test\` script of its package.json, or with pytest or cargo test, and to end by itself.\n\nThen write a few tests for the most important code there. Do not change what the code does.`
  : `${where(dir)} has no command that checks the code style. Set up the one that the other parts of this project use, or the usual one for its language, as a \`lint\` script or its equivalent. Keep to its recommended rules, and correct what it finds without changing what the code does.`;

function Holes({ holes, onStarted }: { holes: Hole[]; onStarted: (run: Run) => void }) {
  const [asking, setAsking] = useState<string>();
  return (
    <ul className="requests">{holes.map((hole) => (
      <li key={hole.dir}>
        <div className="row">
          <span><b>{where(hole.dir)}</b><small>{plural(hole.files, "file")}. It {hole.missing.map((kind) => MISSING[kind]).join(", and ")}.</small></span>
          {asking !== hole.dir && <button className="action" aria-label={`Close the hole in ${where(hole.dir)}`} onClick={() => setAsking(hole.dir)}>Let an agent add {hole.missing.includes("tests") ? "tests" : "it"}</button>}
        </div>
        {asking === hole.dir && <TaskForm title={`${hole.missing.includes("tests") ? "Tests" : "A style check"} for ${where(hole.dir)}`} goal={goalFor(hole)} onStarted={onStarted} onCancel={() => setAsking(undefined)} />}
      </li>
    ))}</ul>
  );
}

/** What is checked on every change without anybody asking, what that has stopped, and what it would miss. */
export function NetView({ onStarted }: { onStarted: (run: Run) => void }) {
  const [net, setNet] = useState<Net>();
  const [error, setError] = useState<string>();
  const [rules, setRules] = useState<{ kept: number; suggested: number }>();
  useEffect(() => { fetchRules().then(({ rules, suggestions }) => setRules({ kept: rules.length, suggested: suggestions.length }), () => { /* The Rules page says what is wrong. */ }); }, []);
  useEffect(() => { fetchNet().then(setNet, (reason: Error) => setError(reason.message)); }, []);
  const stops = net?.stops ?? [];
  const count = useMemo(() => countOf(stops), [stops]);
  const holes = net ? holesIn(net) : [];
  const hasNoRules = rules !== undefined && rules.kept === 0 && rules.suggested > 0;
  const reviewed = stops.filter(({ by }) => by.kind === "review").length;
  const caught = (number: number) => <td className={number > 0 ? "caught" : "quiet"}>{number > 0 ? plural(number, "time") : "Not yet"}</td>;
  return (
    <main className="page">
      <NetTabs at="net" />
      <Intro scene="net" isShort={stops.length > 0} title={stops.length > 0 ? `${plural(stops.length, "problem")} caught in time` : "Mistakes stop here"} steps={[["An agent says it is done", "It cannot decide that alone."], ["Everything below runs", "fastproj finds the commands in your project."], ["Wrong means back", "The agent hears what failed and goes on, until it is right or needs you."]]}>
        Every change goes through the same checks, so neither you nor an agent has to remember them.
      </Intro>
      {error && <pre role="alert">{error}</pre>}
      {!net && !error && <p role="status">Reading what the checks have found…</p>}
      {net && <>
        <h2>What it stopped</h2>
        <Stops stops={stops} tasks={net.tasks} />
        {(holes.length > 0 || hasNoRules) && <>
          <h2>Where a mistake would get through</h2>
          <Holes holes={holes} onStarted={onStarted} />
          {hasNoRules && <div className="panel-offer row"><span><b>No rule says how your code has to be built</b><br /><span className="quiet">Your code already keeps to {plural(rules.suggested, "good habit")}. Without a rule, the next change can break them unnoticed.</span></span><button className="action" onClick={() => go({ type: "rules" })}>See them</button></div>}
        </>}
        <h2>What runs on every change</h2>
        <div className="comparison net"><table>
          <thead><tr><th scope="col">What is made sure of</th><th scope="col">How</th><th scope="col">Has stopped something</th></tr></thead>
          <tbody>
            {net.parts.flatMap(({ dir, checks }) => checks.map(({ name, is_after_every_edit }) => (
              <tr key={`${dir} ${name}`}><th scope="row">{GUARDS[kindOf(name)]}<small>in {where(dir)}</small></th><td><code className="name">{name.replace(/ \([^)]*\)$/, "")}</code>{is_after_every_edit && <small>Also after every edit</small>}</td>{caught(count(name))}</tr>
            )))}
            {OWN.map(({ name, guards, how }) => <tr key={name}><th scope="row">{guards}</th><td>{how}</td>{caught(count(name))}</tr>)}
            <tr><th scope="row">A second agent found no bug</th><td>It reads every change, and did not write it</td>{caught(reviewed)}</tr>
          </tbody>
        </table></div>
      </>}
    </main>
  );
}
