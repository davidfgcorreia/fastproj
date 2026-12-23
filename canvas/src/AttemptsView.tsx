import { Intro } from "./Intro";
import { useEffect, useMemo, useState } from "react";
import { cancelRun, combineAttempts, fetchResults, keepAttempt, type Results, type Run } from "./api";
import { AttemptsForm } from "./AttemptsForm";
import { compare, type Group, groupsOf, pointsOf, roundsOf } from "./attempts";
import { RoundsChart } from "./RoundsChart";
import { RoundsForm } from "./RoundsForm";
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

/** Starts one more attempt, with the best of two. */
function Combine({ runs, onStarted }: { runs: Run[]; onStarted: (runs: Run[]) => void }) {
  const [[keep, take], setPair] = useState([runs[0]?.id ?? "", runs[1]?.id ?? ""]);
  const [what, setWhat] = useState("");
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  const options = runs.map((run) => <option key={run.id} value={run.id}>way {run.attempt?.number}</option>);
  return (
    <section>
      <h2>Take the best of two</h2>
      <p className="quiet">One more agent starts with everything from one way, and brings over what you like in another. Both stay as they are.</p>
      <form className="sentence" onSubmit={(event) => {
        event.preventDefault();
        setIsBusy(true);
        setError(undefined);
        combineAttempts(keep, take, what).then((run) => onStarted([run]), (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
      }}>
        <label>Keep <select value={keep} onChange={(event) => setPair([event.target.value, event.target.value === take ? keep : take])}>{options}</select></label>
        <label>and take <input required placeholder="the faster loading" value={what} onChange={(event) => setWhat(event.target.value)} /></label>
        <label>from <select value={take} onChange={(event) => setPair([event.target.value === keep ? take : keep, event.target.value])}>{options}</select></label>
        <button className="action" disabled={isBusy || !what.trim()}>{isBusy ? "Making the copy…" : "Combine them"}</button>
      </form>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}

function Comparison({ group: { title, runs, kept }, onStarted, onChange }: { group: Group; onStarted: (runs: Run[]) => void; onChange: (run: Run) => void }) {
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
  const rounds = roundsOf(runs);
  const [last, word] = [runs.at(-1), rounds ? "Round" : "Way"];
  const points = rounds ? pointsOf(runs) : [];
  const best = rounds && runs.findLast(({ state }) => state.name === "ready");
  const done = runs.filter((run) => !isInProgress(run));
  const isWaiting = rounds && !rounds.ended && last?.state.name === "needs-you";
  const stateOf = () => {
    if (!rounds || !last) return "";
    const round = `Round ${last.attempt?.number}`;
    if (rounds.ended) return rounds.ended;
    if (isInProgress(last)) return `${round} of at most ${rounds.most} is running.`;
    return isWaiting ? `${round} needs you before the next one can start. ${describe(last)}.` : last.state.name === "cancelled" ? `You stopped it in round ${last.attempt?.number}.` : "The next round starts.";
  };
  const stop = () => {
    if (!last) return;
    setIsBusy(true);
    cancelRun(last.id).then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };
  return (
    <main className="page wide">
      <p><button className="action" onClick={() => go({ type: "attempts", id: undefined })}>All comparisons</button></p>
      <h1>{title}</h1>
      {rounds ? <>
        <p>{stateOf()} {best ? `Round ${best.attempt?.number} is the best so far, and has everything that helped before it.` : "Nothing better was found yet."}</p>
        <p className="row left">
          {isWaiting && last && <button className="action primary" onClick={() => go({ type: "run", id: last.id })}>Look at round {last.attempt?.number}</button>}
          {best && <button className={isWaiting ? "action" : "action primary"} onClick={() => go({ type: "run", id: best.id })}>Open the best one</button>}
          {last && isInProgress(last) && <button className="action" disabled={isBusy} onClick={stop}>Stop here</button>}
        </p>
        {points.length > 1 && <RoundsChart points={points} target={measure?.target ?? null} />}
      </> : <p>{kept ? `You kept way ${kept.attempt?.number}. You can still keep another one.` : "Look at each one, and keep the one that you like best. Nothing is merged until you accept it in its review."}</p>}
      {measure && <p className="quiet">The number comes from <code>{measure.command}</code>, and {measure.is_lower_better ? "lower" : "higher"} is better{measure.target !== null && `, good enough at ${measure.target}`}. It is the middle of three. Times are less exact while other agents work.</p>}
      {error && <p role="alert">{error}</p>}
      <div className="comparison"><table>
        <thead><tr><td />{runs.map((run) => (
          <th key={run.id} scope="col" data-dropped={run.attempt?.is_dropped}>
            <span>{word} {run.attempt?.number}{run === kept && <b className="passed">Kept</b>}</span>
            <p>{run.attempt?.way || (rounds ? (run.attempt?.builds_on?.length ? `Goes on from round ${run.attempt.builds_on[0]}` : "Starts at your code") : "The agent decides.")}</p><small className="quiet">{nameOf(run)}</small>
          </th>
        ))}</tr></thead>
        <tbody>
          <tr><th scope="row">State</th>{runs.map((run) => {
            // The next round has gone on without it, so nobody has to look at its checks.
            const isPassedOver = rounds && run.state.name === "needs-you" && (run !== last || rounds.ended);
            return <td key={run.id} className={isPassedOver ? "quiet" : run.state.name === "needs-you" ? "failed" : run.state.name === "ready" ? "passed" : "quiet"}>{isPassedOver ? "Not better" : describe(run)}</td>;
          })}</tr>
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
              {!rounds && run !== kept && !isInProgress(run) && <button className="action" disabled={isBusy} onClick={() => keep(run)}>Keep this one</button>}
            </p></td>
          ))}</tr>
        </tbody>
      </table></div>
      {!rounds && done.length > 1 && <Combine key={done.length} runs={done} onStarted={onStarted} />}
    </main>
  );
}

export function AttemptsView({ runs, id, isNumber, onStarted, onChange }: { runs: Run[]; id: string | undefined; isNumber: boolean; onStarted: (runs: Run[]) => void; onChange: (run: Run) => void }) {
  const groups = useMemo(() => groupsOf(runs), [runs]);
  const group = groups.find((group) => group.id === id);
  const [isOptimising, setIsOptimising] = useState(isNumber);
  if (group) return <Comparison key={group.id} group={group} onStarted={onStarted} onChange={onChange} />;
  return (
    <main className="page">
      <Intro scene="ways" title="Let agents compete" steps={[["Say what you want", "Once, for all of them."], ["Choose the ways", "Different ideas or different models. Claude can suggest them."], ["Keep the best", "They stand side by side: demo, speed, problems, size and cost."]]}>
        For work with more than one good answer. You can also let one agent improve a number, such as the time of a command, round after round.
      </Intro>
      {groups.length > 0 && <>
        <h2>So far</h2>
        <ul className="requests">{groups.map(({ id, title, runs, kept }) => (
          <li key={id} className="row">
            <span><b>{title}</b><small>{roundsOf(runs) ? `${runs.length} ${runs.length === 1 ? "round" : "rounds"}. ${roundsOf(runs)?.ended ?? ""}` : kept ? `You kept way ${kept.attempt?.number} of ${runs.length}` : `${runs.filter((run) => !isInProgress(run)).length} of ${runs.length} finished`}</small></span>
            <button className="action" aria-label={`${roundsOf(runs) ? "Open" : "Compare"} ${title}`} onClick={() => go({ type: "attempts", id })}>{roundsOf(runs) ? "Open" : "Compare"}</button>
          </li>
        ))}</ul>
        <h2>A new task</h2>
      </>}
      <p><span className="switch" role="group" aria-label="What the agents do">
        <button aria-pressed={!isOptimising} onClick={() => setIsOptimising(false)}>Try several ways</button>
        <button aria-pressed={isOptimising} onClick={() => setIsOptimising(true)}>Improve a number</button>
      </span></p>
      {isOptimising ? <RoundsForm onStarted={onStarted} /> : <AttemptsForm onStarted={onStarted} />}
    </main>
  );
}
