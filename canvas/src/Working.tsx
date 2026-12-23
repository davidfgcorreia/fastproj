import { useEffect, useMemo, useState } from "react";
import type { Activity, Run } from "./api";
import { duration } from "./duration";
import { Progress } from "./Progress";
import { Prose } from "./Prose";
import { storyOf } from "./story";

const STAGES = [["queued", "Get ready"], ["working", "Build"], ["checking", "Check"]] as const;
const ABOUT = {
  queued: "It gets its own copy of your code, and installs what the code needs.",
  working: "It reads the code, writes the change, and hears about mistakes after each edit.",
  checking: "Your tests and checks run, the pages are measured, and a second agent reads the change.",
} as const;

/** What happens while an agent works, so that waiting is not looking at a grey page. */
export function Working({ run, items, usual }: { run: Run; items: Activity[]; /** What a task usually costs here. */ usual: string | undefined }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const story = useMemo(() => storyOf(items, run.workspace), [items, run.workspace]);
  // The checks begin as soon as the agent says that it is done, while its session still waits for what they say.
  const at = run.progress.length > 0 ? 2 : STAGES.findIndex(([name]) => name === run.state.name);
  const name = STAGES[at]?.[0] ?? "working";
  const spent = run.effort.cost_usd + run.review_usd;
  return (
    <div className="working">
      <ol className="how-far" aria-label="How far it is">{STAGES.map(([key, words], index) => <li key={key} data-at={index < at ? "done" : index === at ? "now" : "later"} aria-current={index === at ? "step" : undefined}>{words}</li>)}</ol>
      <p className="quiet">{ABOUT[name]}</p>
      {name === "working" && story.now && <p className="now-doing" role="status">{story.now}</p>}
      {name !== "queued" && story.said && <blockquote><Prose text={story.said} /></blockquote>}
      {run.progress.length > 0 && <Progress steps={run.progress} />}
      <dl>
        <dt>Since</dt><dd>{duration(Math.max(0, now - run.created_at) / 1000)}</dd>
        <dt>Files it read</dt><dd>{story.read}</dd>
        <dt>Cost</dt><dd>{spent > 0 ? `$${spent.toFixed(2)} so far. ` : ""}{usual ? `Tasks here usually cost ${usual}. ` : ""}It stops at ${run.options.budget_usd.toFixed(2)}.</dd>
      </dl>
      {story.changed.length > 0 && <>
        <h3>Files it changed · {story.changed.length}</h3>
        <ul className="plain">{story.changed.map(({ file, times }) => <li key={file}>{file}{times > 1 && <small className="quiet"> {times} times</small>}</li>)}</ul>
      </>}
      <p className="quiet">You can leave this page. It goes on, and the bar on top tells you when it is ready or needs you.</p>
    </div>
  );
}
