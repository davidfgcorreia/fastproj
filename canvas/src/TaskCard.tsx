import type { Task } from "./tasks";
import { ago } from "./ago";
import { Icon } from "./Icons";
import { usePagePicture } from "./PageLooks";
import { go } from "./route";
import { Scene, type SceneName } from "./Scene";

const sceneOf = ({ route, run }: Task): SceneName => (route.type === "design" ? "design" : route.type === "attempts" ? "ways" : run?.source ? "review" : "build");

/** A task with a picture of what it changed, and what to think of it. */
export function TaskCard({ task }: { task: Task }) {
  const { title, note, created, route, verdict, run, group } = task;
  const cover = run?.digest?.cover ?? undefined;
  const { url } = usePagePicture(run?.id ?? "", cover ?? 0, "after", cover !== undefined);
  const tone = verdict?.tone ?? (group === "needs-you" ? "look" : group === "ready" ? "good" : "busy");
  const who = run && !run.source ? "Built by an agent" : run ? "Your own code" : route.type === "design" ? "A design" : "Several ways";
  return (
    <li className="task-card" data-tone={tone}>
      <button onClick={() => go(route)}>
        <span className="cover">{url ? <img src={url} alt="" /> : <Scene name={sceneOf(task)} />}</span>
        <span className="says">
          <b>{title}</b>
          <span className="verdict-line"><Icon name={tone === "good" ? "done" : tone === "bad" ? "problem" : tone === "busy" ? "busy" : "reached"} />{verdict?.title ?? note}</span>
          {verdict && verdict.why && <span className="why">{verdict.why}</span>}
          <small>{who}, {ago(created)}</small>
        </span>
        <Icon name="next" />
      </button>
    </li>
  );
}
