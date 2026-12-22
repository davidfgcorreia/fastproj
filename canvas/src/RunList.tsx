import type { Run } from "./api";
import { go } from "./route";
import { STATE_WORDS } from "./runs";

export function RunList({ runs, selected }: { runs: Run[] | undefined; selected: string | undefined }) {
  return (
    <nav className="runs" aria-label="Runs">
      {runs?.length === 0 && <span className="quiet">No runs yet</span>}
      {runs?.map((run) => (
        <button key={run.id} aria-pressed={run.id === selected} onClick={() => go({ type: "run", id: run.id })}>
          <span>{run.design.title}</span>
          <small data-state={run.state.name}>{STATE_WORDS[run.state.name]}</small>
        </button>
      ))}
    </nav>
  );
}
