import { useEffect, useRef, useState } from "react";
import { learn } from "./learned";
import { fetchMergePlan, type MergePlan, mergeRun, resolveRun, type Run } from "./api";

/** Puts the finished work on the branch that is checked out in the user's folder. */
export function Merge({ run, onChange }: { run: Run; onChange: (run: Run) => void }) {
  const [plan, setPlan] = useState<MergePlan>();
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const { id } = run;
  const top = useRef<HTMLHeadingElement>(null);
  useEffect(() => top.current?.scrollIntoView({ block: "nearest" }), [plan]);
  useEffect(() => {
    let isCurrent = true;
    const read = () => fetchMergePlan(id).then(
      (plan) => { if (isCurrent) { setPlan(plan); setError(undefined); } },
      (reason: Error) => { if (isCurrent) { setPlan(undefined); setError(reason.message); } },
    );
    void read();
    // The user can switch branches in a terminal and come back.
    window.addEventListener("focus", read);
    return () => { isCurrent = false; window.removeEventListener("focus", read); };
  }, [id]);
  const attempt = <T,>(work: Promise<T>, done: (value: T) => void) => {
    setIsBusy(true);
    setError(undefined);
    work.then(done, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };

  return (
    <>
      <h3 ref={top}>{plan?.outcome.name === "clean" ? "One more step" : "Your branch"}</h3>
      {plan?.outcome.name === "empty" && <p>No file was changed, so there is nothing to merge.</p>}
      {plan?.outcome.name === "merged" && <><p><b>It is part of <code>{plan.into}</code> now.</b> Your files have the change.</p><p className="quiet">While it is the last commit, you can take it back in a terminal with <code className="name">git revert -m 1 HEAD</code>.</p></>}
      {plan?.outcome.name === "clean" && <>
        <p className="quiet">Adds one merge commit in your folder. What you have not committed stays as it is.</p>
        {plan.undecided.length > 0 && <>
          <p>Both sides changed these files, and git could not show both versions in one. Look at them first:</p>
          <ul>{plan.undecided.map((file) => <li key={file}>{file}</li>)}</ul>
        </>}
        <button className="action primary" disabled={isBusy} onClick={() => attempt(mergeRun(id), (plan) => { setPlan(plan); if (plan.outcome.name === "merged") { if (!run.source) learn("kept"); onChange({ ...run, is_merged: true }); } })}>{isBusy ? "Merging…" : `Merge into ${plan.into}`}</button>
      </>}
      {plan?.outcome.name === "conflicts" && <>
        <p><code>{plan.into}</code> changed in the same places since this run began:</p>
        <ul>{plan.outcome.files.map((file) => <li key={file}>{file}</li>)}</ul>
        <p className="quiet">The agent can bring both sides together in its own copy. Your folder stays as it is until you merge.</p>
        <button className="action" disabled={isBusy} onClick={() => attempt(resolveRun(id), onChange)}>{isBusy ? "Bringing them together…" : "Let the agent settle this"}</button>
      </>}
      {error && <p role="alert">{error}</p>}
    </>
  );
}
