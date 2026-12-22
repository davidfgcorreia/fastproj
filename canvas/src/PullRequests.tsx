import { useEffect, useState } from "react";
import { fetchPullRequests, type OpenRequest, type Run, takeIn } from "./api";

export function PullRequests({ onStarted }: { onStarted: (run: Run) => void }) {
  const [requests, setRequests] = useState<OpenRequest[]>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState<number>();
  useEffect(() => {
    let isCurrent = true;
    fetchPullRequests().then(
      (requests) => { if (isCurrent) setRequests(requests); },
      (reason: Error) => { if (isCurrent) setError(reason.message); },
    );
    return () => { isCurrent = false; };
  }, []);

  function start(number: number) {
    setBusy(number);
    setError(undefined);
    takeIn(number).then(onStarted, (reason: Error) => { setError(reason.message); setBusy(undefined); });
  }

  return (
    <main className="page">
      <h1>Pull requests</h1>
      <p>Takes a pull request in, runs the checks on it, lets an agent review it, and shows it on the graph with its pages live. Nothing is sent to GitHub until you say so.</p>
      {error && <pre role="alert">{error}</pre>}
      {!requests && !error && <p className="quiet">Asking GitHub…</p>}
      {requests?.length === 0 && <p className="quiet">There are no open pull requests.</p>}
      <ul className="requests">{requests?.map(({ number, title, author, isDraft }) => (
        <li key={number} className="row">
          <span><b>{title}</b><small>#{number} by {author.login}{isDraft && ", draft"}</small></span>
          <button className="action" disabled={busy !== undefined} onClick={() => start(number)}>{busy === number ? "Fetching…" : "Review"}</button>
        </li>
      ))}</ul>
    </main>
  );
}
