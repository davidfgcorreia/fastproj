import { ActivityFeed } from "./ActivityFeed";
import { useState } from "react";
import { type Activity, type CheckResult, deleteRun, nextLimit, raiseLimit, type FileDiff, type Reached, type Results, type Run } from "./api";
import { DemoPlayer } from "./DemoPlayer";
import { FindingList } from "./FindingList";
import { Merge } from "./Merge";
import { NoteList } from "./NoteList";
import type { Notes } from "./notes";
import { Numbers } from "./Numbers";
import { PageLooks } from "./PageLooks";
import { CommentOnSource, PullRequest } from "./PullRequest";
import { relative } from "./paths";
import { ReachList } from "./Reach";
import { RunActions } from "./RunActions";
import { Progress } from "./Progress";
import { Prose } from "./Prose";
import { go } from "./route";
import { Team } from "./Team";
import { isInProgress, STATE_WORDS } from "./runs";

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

function RaiseLimit({ run, onChange }: { run: Run; onChange: (run: Run) => void }) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const spent = run.effort.cost_usd + run.review_usd;
  function raise() {
    setIsBusy(true);
    raiseLimit(run.id, nextLimit(spent)).then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  }
  return (
    <>
      <p>${spent.toFixed(2)} of ${run.options.budget_usd} is spent. The agent can go on when you allow more.</p>
      <button className="action primary" disabled={isBusy} onClick={raise}>Allow ${nextLimit(spent)} in total</button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

function DeleteRun({ run, onDeleted }: { run: Run; onDeleted: (id: string) => void }) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  function remove() {
    if (!window.confirm(`Delete “${run.design.title}” and its branch ${run.branch}? What was built there is lost, unless you merged or published it.`)) return;
    setIsBusy(true);
    deleteRun(run.id).then(() => onDeleted(run.id), (reason: Error) => { setError(reason.message); setIsBusy(false); });
  }
  return (
    <>
      <h3>Remove</h3>
      <button className="action danger" disabled={isBusy} onClick={remove}>{isBusy ? "Deleting…" : "Delete this run"}</button>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

export function RunPanel({ run, notes, files, reached, activity, results, onResults, onChange, onDeleted, onOpenFile, onOpenBlock }: {
  run: Run;
  notes: Notes | undefined;
  files: FileDiff[] | undefined;
  reached: Reached[];
  activity: { items: Activity[]; error: string | undefined };
  results: Results | undefined;
  onResults: (results: Results) => void;
  onChange: (run: Run) => void;
  onDeleted: (id: string) => void;
  onOpenFile: (file: string) => void;
  onOpenBlock: (id: string) => void;
}) {
  const { state, workspace } = run;
  return (
    <>
      {run.part && <button className="action" onClick={() => run.part && go({ type: "design", id: run.part.feature })}>Back to the feature</button>}
      <h2>{run.design.title}</h2>
      <p className="goal text"><Prose text={run.design.goal.replace(/^## /gm, "")} /></p>
      {(run.messages?.length ?? 0) > 0 && (
        <details>
          <summary>What you asked for later</summary>
          <ol className="said">{run.messages?.map((message, index) => <li key={index}>{message}</li>)}</ol>
        </details>
      )}
      <p className="state" data-state={state.name} role="status">{STATE_WORDS[state.name]}</p>
      {isInProgress(run) && run.progress.length > 0 && <Progress steps={run.progress} />}
      {state.name === "needs-you" && <pre className="reason">{relative(state.reason, workspace)}</pre>}
      {run.is_over_limit && !run.part?.ticket && <RaiseLimit run={run} onChange={onChange} />}
      {notes && <NoteList run={run} notes={notes} onChange={onChange} onOpenFile={onOpenFile} />}
      <RunActions run={run} onChange={onChange} />
      <Team items={activity.items} workspace={workspace} isRunning={isInProgress(run)} />
      {results?.recording && <DemoPlayer runId={run.id} recording={results.recording} />}
      {results?.findings && (
        <FindingList run={run} findings={results.findings} onResults={onResults} onChange={onChange} onOpenFile={onOpenFile} />
      )}
      {reached.length > 0 && <>
        <h3>Unchanged pages that can notice this</h3>
        <ReachList reached={reached} onOpen={onOpenBlock} />
      </>}
      {results?.report && <PageLooks runId={run.id} report={results.report} />}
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
      {!isInProgress(run) && <Numbers run={run} report={results?.report ?? null} reviewCost={results?.findings?.cost_usd} />}
      {results && run.source && <CommentOnSource run={run} open={results.findings?.items.filter(({ status }) => status === "open").length ?? 0} />}
      {!isInProgress(run) && !run.part?.ticket && (!run.source || (run.source.type === "local" && run.source.branch !== null)) && <Merge key={run.state.name} run={run} onChange={onChange} />}
      {results && !run.part?.ticket && run.source?.type !== "pull-request" && (
        <PullRequest run={run} request={results.pull_request} onPublished={(pull_request) => onResults({ ...results, pull_request })} />
      )}
      <h3>Activity, newest first</h3>
      {activity.error && <p role="alert">{activity.error}</p>}
      <ActivityFeed items={activity.items} workspace={workspace} />
      {!isInProgress(run) && !run.part && <DeleteRun run={run} onDeleted={onDeleted} />}
    </>
  );
}
