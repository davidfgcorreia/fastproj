import { useState } from "react";
import { commentOnSource, fetchPlan, publish, type Plan, type PullRequest as Request, type Run } from "./api";

/** Two steps, because the second one makes the work visible to others. */
export function PullRequest({ run, request, onPublished }: { run: Run; request: Request | null; onPublished: (request: Request) => void }) {
  const [plan, setPlan] = useState<Plan>();
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const attempt = <T,>(work: Promise<T>, done: (value: T) => void) => {
    setIsBusy(true);
    setError(undefined);
    work.then(done, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };

  return (
    <>
      <h3>GitHub</h3>
      {request && <p><a href={request.url} target="_blank" rel="noreferrer">{request.url}</a></p>}
      {!plan && (
        <button className="action" disabled={isBusy} onClick={() => attempt(fetchPlan(run.id), setPlan)}>
          {request ? "Update the pull request" : "Prepare a pull request"}
        </button>
      )}
      {plan && (
        <form onSubmit={(event) => {
          event.preventDefault();
          const form = new FormData(event.currentTarget);
          attempt(
            publish(run.id, {
              title: String(form.get("title") ?? plan.title), body: String(form.get("body") ?? plan.body),
              is_draft: form.has("draft"), with_findings: form.has("findings"),
            }),
            (request) => { setPlan(undefined); onPublished(request); },
          );
        }}>
          <p>
            Pushes the branch <code>{plan.branch}</code> to <b>{plan.repo}</b>
            {request ? "." : <> and asks to merge it into <code>{plan.into}</code>.</>}
            {" "}{plan.is_private ? "The people with access to this private repository can see it." : <b>This repository is public, so everyone can see it.</b>}
          </p>
          {plan.unpublished.length > 0 && <>
            <p>These commits of yours are not on GitHub yet. They go along:</p>
            <ul>{plan.unpublished.map((commit) => <li key={commit}>{commit}</li>)}</ul>
          </>}
          {!request && <>
            <label className="field">Title<input name="title" defaultValue={plan.title} required /></label>
            <label className="field">Text<textarea name="body" rows={12} defaultValue={plan.body} /></label>
            <label className="check"><input type="checkbox" name="draft" defaultChecked /> As a draft</label>
          </>}
          {plan.comments > 0 && (
            <label className="check">
              <input type="checkbox" name="findings" /> Add the {plan.comments} open {plan.comments === 1 ? "finding" : "findings"} as review comments
            </label>
          )}
          <p className="row">
            <button className="action primary" disabled={isBusy}>{isBusy ? "Sending…" : request ? "Push the changes" : "Open the pull request"}</button>
            <button type="button" className="action" onClick={() => setPlan(undefined)}>Cancel</button>
          </p>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
    </>
  );
}

/** Sends the findings to the pull request that this run is about. */
export function CommentOnSource({ run, open }: { run: Run; open: number }) {
  const [message, setMessage] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const { source } = run;
  if (source?.type !== "pull-request") return null;
  function send() {
    if (source?.type !== "pull-request" || !window.confirm(`Send ${open} review comments to ${source.url}? They appear under your name.`)) return;
    setIsBusy(true);
    commentOnSource(run.id).then(() => setMessage("Sent."), (reason: Error) => setMessage(reason.message)).finally(() => setIsBusy(false));
  }
  return (
    <>
      <h3>GitHub</h3>
      <p><a href={source.url} target="_blank" rel="noreferrer">#{source.number} by {source.author.login}</a></p>
      {open > 0 && <button className="action" disabled={isBusy} onClick={send}>Send the open findings as review comments</button>}
      {message && <p role="status">{message}</p>}
    </>
  );
}
