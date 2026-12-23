import { useEffect, useMemo, useState } from "react";
import { fetchResults, keepAttempt, type Results, type Run } from "./api";
import { AttemptsForm } from "./AttemptsForm";
import { compare, type Group, groupsOf } from "./attempts";
import { DemoStage } from "./DemoPlayer";
import { go } from "./route";
import { isInProgress, STATE_WORDS } from "./states";

/** What the finished runs say about themselves. Read again when one of them finishes another turn. */
function useAllResults(runs: Run[]): ReadonlyMap<string, Results> {
  const [all, setAll] = useState<ReadonlyMap<string, Results>>(new Map());
  const finished = runs.filter((run) => !isInProgress(run)).map(({ id }) => id).join(" ");
  useEffect(() => {
    let isCurrent = true;
    setAll(new Map());
    for (const id of finished.split(" ").filter(Boolean)) {
      fetchResults(id).then((results) => { if (isCurrent) setAll((old) => new Map(old).set(id, results)); }, () => { /* Its column says that there is nothing. */ });
    }
    return () => { isCurrent = false; };
  }, [finished]);
  return all;
}

const nameOf = (run: Run) => run.options.model ?? "default model";

function describe(run: Run): string {
  if (isInProgress(run)) return run.progress.findLast(({ done }) => !done)?.name ?? STATE_WORDS[run.state.name];
  return run.state.name === "needs-you" ? (run.state.reason.split("\n")[0] ?? "") : STATE_WORDS[run.state.name];
}

function Comparison({ group: { title, runs, kept }, onChange }: { group: Group; onChange: (run: Run) => void }) {
  const results = useAllResults(runs);
  const rows = useMemo(() => compare(runs, results), [runs, results]);
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const keep = (run: Run) => {
    setIsBusy(true);
    setError(undefined);
    keepAttempt(run.id).then((run) => { onChange(run); go({ type: "run", id: run.id }); }, (reason: Error) => { setError(reason.message); setIsBusy(false); });
  };
  const measure = runs[0]?.attempt?.measure;
  return (
    <main className="page wide">
      <p><button className="action" onClick={() => go({ type: "attempts", id: undefined })}>All attempts</button></p>
      <h1>{title}</h1>
      <p>{kept ? `You kept way ${kept.attempt?.number}. You can still keep another one.` : "Look at each one, and keep the one that you like best. Nothing is merged until you accept it in its review."}</p>
      {measure && <p className="quiet">The number comes from <code>{measure.command}</code>, and {measure.is_lower_better ? "lower" : "higher"} is better{measure.target !== null && `, good enough at ${measure.target}`}. It is the middle of three. Times are less exact while other agents work.</p>}
      {error && <p role="alert">{error}</p>}
      <div className="comparison"><table>
        <thead><tr><td />{runs.map((run) => (
          <th key={run.id} scope="col" data-dropped={run.attempt?.is_dropped}>
            <span>Way {run.attempt?.number}{run === kept && <b className="passed">Kept</b>}</span>
            <p>{run.attempt?.way || "The agent decides."}</p><small className="quiet">{nameOf(run)}</small>
          </th>
        ))}</tr></thead>
        <tbody>
          <tr><th scope="row">State</th>{runs.map((run) => <td key={run.id} className={run.state.name === "needs-you" ? "failed" : run.state.name === "ready" ? "passed" : "quiet"}>{describe(run)}</td>)}</tr>
          <tr><th scope="row">Demo</th>{runs.map((run) => {
            const recording = results.get(run.id)?.recording;
            return <td key={run.id}>{recording ? <DemoStage runId={run.id} recording={recording} /> : <span className="quiet">{isInProgress(run) ? "Not yet" : "None"}</span>}</td>;
          })}</tr>
          {rows.map(({ name, cells }) => (
            <tr key={name}><th scope="row">{name}</th>{cells.map(({ text, isBest }, index) => <td key={runs[index]?.id}>{text}{isBest && <b className="passed">Best</b>}</td>)}</tr>
          ))}
          <tr><td />{runs.map((run) => (
            <td key={run.id}><p className="row left">
              <button className={run === kept ? "action primary" : "action"} onClick={() => go({ type: "run", id: run.id })}>Open its review</button>
              {run !== kept && !isInProgress(run) && <button className="action" disabled={isBusy} onClick={() => keep(run)}>Keep this one</button>}
            </p></td>
          ))}</tr>
        </tbody>
      </table></div>
    </main>
  );
}

export function AttemptsView({ runs, id, onStarted, onChange }: { runs: Run[]; id: string | undefined; onStarted: (runs: Run[]) => void; onChange: (run: Run) => void }) {
  const groups = useMemo(() => groupsOf(runs), [runs]);
  const group = groups.find((group) => group.id === id);
  if (group) return <Comparison key={group.id} group={group} onChange={onChange} />;
  return (
    <main className="page">
      <h1>Try it in several ways</h1>
      <p>Several agents do the same task, each in another way. You compare what they made side by side and keep one.</p>
      {groups.length > 0 && <>
        <h2>So far</h2>
        <ul className="requests">{groups.map(({ id, title, runs, kept }) => (
          <li key={id} className="row">
            <span><b>{title}</b><small>{kept ? `You kept way ${kept.attempt?.number} of ${runs.length}` : `${runs.filter((run) => !isInProgress(run)).length} of ${runs.length} finished`}</small></span>
            <button className="action" aria-label={`Compare ${title}`} onClick={() => go({ type: "attempts", id })}>Compare</button>
          </li>
        ))}</ul>
        <h2>A new task</h2>
      </>}
      <AttemptsForm onStarted={onStarted} />
    </main>
  );
}
