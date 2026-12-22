import { ActivityFeed } from "./ActivityFeed";
import type { Activity, CheckResult, FileDiff, Run } from "./api";
import { relative } from "./paths";
import { RunActions } from "./RunActions";
import { STATE_WORDS } from "./runs";

function Check({ check, workspace }: { check: CheckResult; workspace: string }) {
  const [tone, words] = check.passed ? ["passed", "Passed"]
    : check.failed_before ? ["quiet", "Already failed before this run"] : ["failed", "Failed"];
  const verdict = <b className={tone}>{words}</b>;
  if (check.passed || !check.output) return <li>{verdict} {check.name}</li>;
  return (
    <li>
      <details>
        <summary>{verdict} {check.name}</summary>
        <pre>{relative(check.output, workspace)}</pre>
      </details>
    </li>
  );
}

export function RunPanel({ run, files, activity, onChange, onOpenFile }: {
  run: Run;
  files: FileDiff[] | undefined;
  activity: { items: Activity[]; error: string | undefined };
  onChange: (run: Run) => void;
  onOpenFile: (file: string) => void;
}) {
  const { state, workspace } = run;
  return (
    <>
      <h2>{run.design.title}</h2>
      <p>{run.design.goal}</p>
      <p className="state" data-state={state.name} role="status">{STATE_WORDS[state.name]}</p>
      {state.name === "needs-you" && <pre className="reason">{relative(state.reason, workspace)}</pre>}
      <dl>
        <dt>Cost</dt><dd>${run.cost_usd.toFixed(2)}</dd>
        <dt>Turns</dt><dd>{run.turns}</dd>
      </dl>
      <RunActions run={run} onChange={onChange} />
      <h3>Checks</h3>
      {run.checks.length === 0 ? <p className="quiet">No checks have run yet.</p> : (
        <ul className="checks">{run.checks.map((check) => <Check key={check.name} check={check} workspace={workspace} />)}</ul>
      )}
      <h3>Changed files</h3>
      {files === undefined && <p className="quiet">Listed once the run stops.</p>}
      {files?.length === 0 && <p className="quiet">No files changed.</p>}
      <ul>{files?.map(({ file }) => (
        <li key={file}><button onClick={() => onOpenFile(file)}>{file}</button></li>
      ))}</ul>
      <h3>Activity, newest first</h3>
      {activity.error && <p role="alert">{activity.error}</p>}
      <ActivityFeed items={activity.items} workspace={workspace} />
    </>
  );
}
