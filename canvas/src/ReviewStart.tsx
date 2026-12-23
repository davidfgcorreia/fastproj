import { Intro } from "./Intro";
import { ago } from "./ago";
import { go } from "./route";
import { TaskCard } from "./TaskCard";
import { tasksOf } from "./tasks";
import { verdictOf } from "./verdict";
import { type ReactNode, useEffect, useState } from "react";
import { fetchPullRequests, fetchWork, type OpenRequest, type Run, takeIn, takeInCommit, takeInWork, type Work } from "./api";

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
export function ReviewStart({ runs, onStarted }: { runs: Run[]; onStarted: (run: Run) => void }) {
  const work = useLoaded<Work>(fetchWork);
  const requests = useLoaded<OpenRequest[]>(fetchPullRequests);
  const [busy, setBusy] = useState<string>();
  const [error, setError] = useState<string>();

  const row = (key: string, title: string, details: ReactNode, start: () => Promise<Run>, isSame: (source: NonNullable<Run["source"]>) => boolean) => {
    const known = runs.filter(({ source }) => source && isSame(source)).sort((a, b) => b.created_at - a.created_at)[0];
    return (
    <li key={key} className="row">
      <span><b>{title}</b><small>{details}</small>{known && <small>Tried {ago(known.created_at)}: {verdictOf(known).title}</small>}</span>
      <span className="row">
      {known && <button className="action" aria-label={`See the review of ${title}`} onClick={() => go({ type: "run", id: known.id })}>See the review</button>}
      <button className="action" title="Runs the checks and lets Claude read the change. Usually less than a dollar." aria-label={`Review ${title}`} disabled={busy !== undefined} onClick={() => {
        setBusy(key);
        setError(undefined);
        start().then(onStarted, (reason: Error) => { setError(reason.message); setBusy(undefined); });
      }}>{busy === key ? "Copying…" : known ? "Review again" : "Review"}</button>
      </span>
    </li>
    );
  };
  const own = work.value;
  const isListed = ({ branch, commit }: { branch: string | null; commit?: string }) => (commit ? own?.commits.some(({ id }) => id === commit) : branch === null ? (own?.uncommitted ?? 0) > 0 : own?.branches.some(({ name }) => name === branch));
  // What was reviewed can be committed or merged since. The review is still worth finding.
  const earlier = own ? tasksOf(runs, []).filter(({ run }) => run?.source?.type === "local" && !isListed(run.source)) : [];
  return (
    <main className="page">
      <Intro scene="review" title="Look before you keep it" steps={[["Choose code", "Your own branch, what you have not committed, a commit, or a pull request."], ["fastproj tries it", "It runs the checks on a copy, and Claude reads the change. That usually costs less than a dollar."], ["You see what it does", "Pages before and after, what can break, and the new version running."]]}>
        For code that is already written, by you or by somebody else. What agents build here is reviewed by itself.
      </Intro>
      {error && <pre role="alert">{error}</pre>}
      <h2>Your work</h2>
      {work.error && <pre role="alert">{work.error}</pre>}
      {own && own.uncommitted + own.branches.length === 0 && <p className="quiet">Everything is committed, and no branch is ahead of the main branch.</p>}
      <ul className="requests">
        {own && own.uncommitted > 0 && row("uncommitted", "Uncommitted changes", count(own.uncommitted, "file"), () => takeInWork(null), (source) => source.type === "local" && source.branch === null && !source.commit)}
        {own?.branches.map(({ name, commits, subject }) => row(`branch ${name}`, name, `${count(commits, "commit")}, the last is “${subject}”`, () => takeInWork(name), (source) => source.type === "local" && source.branch === name))}
      </ul>
      {own && own.commits.length > 0 && <>
        <h2>Newest commits</h2>
        <p className="quiet">Already on your branch, by you or by somebody else. Look at one that you did not read.</p>
        <ul className="requests">{own.commits.map(({ id, subject, author, at }) => row(`commit ${id}`, subject, `${author}, ${ago(at)}`, () => takeInCommit(id), (source) => source.type === "local" && source.commit === id))}</ul>
      </>}
      {earlier.length > 0 && <>
        <h2>Reviewed earlier</h2>
        <ul className="task-cards">{earlier.map((task) => <TaskCard key={task.id} task={task} isSmall />)}</ul>
      </>}
      <h2>Open pull requests</h2>
      {requests.error && <p className="quiet">{requests.error}</p>}
      {!requests.value && !requests.error && <p className="quiet">Asking GitHub…</p>}
      {requests.value && requests.value.length > 0 && <p className="quiet">Nothing is sent to GitHub until you say so.</p>}
      {requests.value?.length === 0 && <p className="quiet">There are none.</p>}
      <ul className="requests">{requests.value?.map(({ number, title, author, isDraft }) => (
        row(`request ${number}`, title, `#${number} by ${author.login}${isDraft ? ", draft" : ""}`, () => takeIn(number), (source) => source.type === "pull-request" && source.number === number)
      ))}</ul>
    </main>
  );
}
