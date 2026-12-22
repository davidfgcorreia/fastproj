import type { Feature, Run } from "./api";
import { go } from "./route";
import { STATE_WORDS } from "./runs";

/** Features that are being built, and runs. The run of a ticket shows in its feature. */
export function RunList({ runs, features, selected }: { runs: Run[] | undefined; features: Feature[] | undefined; selected: string | undefined }) {
  const shown = runs?.filter((run) => !run.part?.ticket);
  const building = features?.filter(({ stage }) => stage.name === "building" && !stage.whole) ?? [];
  return (
    <nav className="runs" aria-label="Runs">
      {shown?.length === 0 && building.length === 0 && <span className="quiet">No runs yet</span>}
      {building.map(({ id, design, progress }) => {
        const needs = progress.some(({ status }) => status === "needs-you");
        return (
          <button key={id} aria-pressed={id === selected} onClick={() => go({ type: "design", id })}>
            <span>{design.title}</span>
            <small data-state={needs ? "needs-you" : "working"}>{needs ? "Needs you" : `${progress.filter(({ status }) => status === "done").length} of ${progress.length} tickets`}</small>
          </button>
        );
      })}
      {shown?.map((run) => (
        <button key={run.id} aria-pressed={run.id === selected} onClick={() => go({ type: "run", id: run.id })}>
          <span>{run.design.title}</span>
          <small data-state={run.state.name}>{STATE_WORDS[run.state.name]}</small>
        </button>
      ))}
    </nav>
  );
}
