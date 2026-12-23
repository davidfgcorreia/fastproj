import { ActivityFeed } from "./ActivityFeed";
import { useMemo, useState } from "react";
import { Mistakes } from "./Mistakes";
import { ProvenList } from "./PromiseItem";
import { type Activity, checkRun, type CheckResult, deleteRun, nextLimit, raiseLimit, type FileDiff, type Reached, type Results, type Run } from "./api";
import { DemoPlayer } from "./DemoPlayer";
import { FindingList } from "./FindingList";
import { NoteList } from "./NoteList";
import type { Notes } from "./notes";
import { Effort, Speeds } from "./Numbers";
import { Obstacles } from "./Obstacles";
import { PageLooks } from "./PageLooks";
import { relative } from "./paths";
import { ReachList } from "./Reach";
import { Working } from "./Working";
import { Prose } from "./Prose";
import { storyOf } from "./story";
import { Team } from "./Team";
import { isInProgress } from "./states";
import { Answer } from "./Answer";
import { verdictOf } from "./verdict";

function Check({ check, workspace }: { check: CheckResult; workspace: string }) {
  // An agent cannot answer this, so it is open for the user to read.
  const isForUser = !check.passed && !check.failed_before && !check.is_for_agent;
  const [tone, words] = isForUser ? ["asks", "You decide"] : check.passed ? ["passed", "Passed"]
    : check.failed_before ? ["quiet", "Already failed before this run"] : ["failed", "Failed"];
  const verdict = <b className={tone}>{words}</b>;
  if (check.passed || !check.output) return <li>{verdict} {check.name}</li>;
  return (
    <li>
      <details open={isForUser}>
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

/** For a run that stopped before its first check, so nothing here says what to do about it. */
function TryAgain({ run, onChange }: { run: Run; onChange: (run: Run) => void }) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  function start() {
    setIsBusy(true);
    checkRun(run.id).then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  }
  return (
    <>
      <button className="action primary" disabled={isBusy} onClick={start}>Try again</button>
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

export function RunPanel({ onTry, isOnlyNew, run, usual, notes, files, reached, activity, results, onResults, onChange, onDeleted, onOpenFile, onOpenBlock, tables }: {
  onTry: ((path: string) => void) | undefined;
  /** `files` only has what is new. */
  isOnlyNew: boolean;
  run: Run;
  /** What a task usually costs here. */
  usual: string | undefined;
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
  /** Those that the change touches. */
  tables: string[];
}) {
  const { state, workspace } = run;
  const { said } = useMemo(() => storyOf(activity.items, workspace), [activity.items, workspace]);
  const open = run.checks.filter(({ passed }) => !passed);
  const passed = run.checks.filter((check) => check.passed);
  const list = (checks: CheckResult[]) => <ul className="checks">{checks.map((check) => <Check key={check.name} check={check} workspace={workspace} />)}</ul>;
  if (isInProgress(run)) return (
    <>
      <h2>{run.design.title}</h2>
      <Working run={run} items={activity.items} usual={usual} />
      <Team items={activity.items} workspace={workspace} isRunning />
      {run.design.goal && <details><summary>What was asked for</summary><p className="goal text"><Prose text={run.design.goal.replace(/^## /gm, "")} /></p></details>}
      {activity.error && <p role="alert">{activity.error}</p>}
      <h3>Everything it did, newest first</h3>
      <ActivityFeed items={activity.items} workspace={workspace} />
    </>
  );
  return (
    <>
      <h2>{run.design.title}</h2>
      <Answer run={run} results={results} tables={tables} files={files?.length} onTry={onTry} />
      {!run.source && said && <><h3>What the agent says about it</h3><blockquote className="own-words"><Prose text={said} /></blockquote></>}
      {state.name === "needs-you" && state.reason.trim() !== verdictOf(run).why && <details><summary>What stopped it</summary><pre className="reason">{relative(state.reason, workspace)}</pre></details>}
      {run.is_over_limit && !run.part?.ticket && <RaiseLimit run={run} onChange={onChange} />}
      {state.name === "needs-you" && run.source && run.checks.length === 0 && <TryAgain run={run} onChange={onChange} />}
      {run.design.goal && (
        <details>
          <summary>What was asked for</summary>
          <p className="goal text"><Prose text={run.design.goal.replace(/^## /gm, "")} /></p>
          {(run.messages?.length ?? 0) > 0 && <ol className="said">{run.messages?.map((message, index) => <li key={index}>{message}</li>)}</ol>}
        </details>
      )}
      {notes && <NoteList run={run} notes={notes} onChange={onChange} onOpenFile={onOpenFile} />}
      <Team items={activity.items} workspace={workspace} isRunning={false} />
      {results?.recording && <DemoPlayer runId={run.id} recording={results.recording} onTry={onTry} />}
      {results?.findings && (
        <FindingList run={run} findings={results.findings} onResults={onResults} onChange={onChange} onOpenFile={onOpenFile} />
      )}
      <h3>Checks</h3>
      {run.checks.length === 0 && <p className="quiet">No checks have run.</p>}
      {list(open)}
      {passed.length > 0 && <details><summary><b className="passed">{passed.length} passed</b></summary>{list(passed)}</details>}
      {run.mistakes && run.mistakes.length > 0 && <Mistakes mistakes={run.mistakes} onOpenFile={onOpenFile} />}
      {run.proven && run.proven.length > 0 && <ProvenList proven={run.proven} onOpenFile={onOpenFile} />}
      {results && <Speeds report={results.report} />}
      {results?.report && <PageLooks runId={run.id} report={results.report} />}
      {results?.report && <Obstacles run={run} pages={results.report.pages} onChange={onChange} />}
      {reached.length > 0 && <>
        <h3>Unchanged pages that can notice this</h3>
        <ReachList reached={reached} onOpen={onOpenBlock} />
      </>}
      <h3>{isOnlyNew ? "Files changed since your last look" : "Changed files"}{files && files.length > 0 && ` · ${files.length}`}</h3>
      {files === undefined && <p className="quiet">Listed once the run stops.</p>}
      {files?.length === 0 && <p className="quiet">No files changed.</p>}
      <ul>{files?.map(({ file }) => (
        <li key={file}><button onClick={() => onOpenFile(file)}>{file}</button></li>
      ))}</ul>
      <Effort run={run} reviewCost={results?.findings?.cost_usd} />
      <h3>Activity, newest first</h3>
      {activity.error && <p role="alert">{activity.error}</p>}
      <ActivityFeed items={activity.items} workspace={workspace} />
      {!run.part && <DeleteRun run={run} onDeleted={onDeleted} />}
    </>
  );
}
