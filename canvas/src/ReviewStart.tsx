import { type ReactNode, useEffect, useState } from "react";
import { fetchPullRequests, fetchWork, type OpenRequest, type Run, takeIn, takeInWork, type Work } from "./api";

type Loaded<T> = { value?: T; error?: string };

function useLoaded<T>(load: () => Promise<T>): Loaded<T> {
  const [state, setState] = useState<Loaded<T>>({});
  useEffect(() => {
    let isCurrent = true;
    load().then(
      (value) => { if (isCurrent) setState({ value }); },
      (reason: Error) => { if (isCurrent) setState({ error: reason.message }); },
    );
    return () => { isCurrent = false; };
  }, []);
  return state;
}

const count = (number: number, word: string) => `${number} ${word}${number === 1 ? "" : "s"}`;

/** Finished code that can be checked and reviewed like the work of an agent. */
export function ReviewStart({ onStarted }: { onStarted: (run: Run) => void }) {
  const work = useLoaded<Work>(fetchWork);
  const requests = useLoaded<OpenRequest[]>(fetchPullRequests);
  const [busy, setBusy] = useState<string>();
  const [error, setError] = useState<string>();

  const row = (key: string, title: string, details: ReactNode, start: () => Promise<Run>) => (
    <li key={key} className="row">
      <span><b>{title}</b><small>{details}</small></span>
      <button className="action" aria-label={`Review ${title}`} disabled={busy !== undefined} onClick={() => {
        setBusy(key);
        setError(undefined);
        start().then(onStarted, (reason: Error) => { setError(reason.message); setBusy(undefined); });
      }}>{busy === key ? "Copying…" : "Review"}</button>
    </li>
  );
  const own = work.value;
  return (
    <main className="page">
      <h1>Review finished code</h1>
      <p>Runs the checks on a copy, lets an agent review it, and shows the changes on the graph with their pages live. Your folder stays as it is.</p>
      {error && <pre role="alert">{error}</pre>}
      <h2>Your work</h2>
      {work.error && <pre role="alert">{work.error}</pre>}
      {own && own.uncommitted + own.branches.length === 0 && <p className="quiet">Everything is committed, and no branch is ahead of the main branch.</p>}
      <ul className="requests">
        {own && own.uncommitted > 0 && row("uncommitted", "Uncommitted changes", count(own.uncommitted, "file"), () => takeInWork(null))}
        {own?.branches.map(({ name, commits, subject }) => row(`branch ${name}`, name, `${count(commits, "commit")}, the last is “${subject}”`, () => takeInWork(name)))}
      </ul>
      <h2>Open pull requests</h2>
      {requests.error && <p className="quiet">{requests.error}</p>}
      {!requests.value && !requests.error && <p className="quiet">Asking GitHub…</p>}
      {requests.value && requests.value.length > 0 && <p className="quiet">Nothing is sent to GitHub until you say so.</p>}
      {requests.value?.length === 0 && <p className="quiet">There are none.</p>}
      <ul className="requests">{requests.value?.map(({ number, title, author, isDraft }) => (
        row(`request ${number}`, title, `#${number} by ${author.login}${isDraft ? ", draft" : ""}`, () => takeIn(number))
      ))}</ul>
    </main>
  );
}
