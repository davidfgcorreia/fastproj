import { useEffect, useRef, useState } from "react";
import { type Activity, fetchActivity, fetchReview, fetchRuns, fetchResults, type Results, type Review, type Run, type State } from "./api";
import { poll } from "./poll";

export const STATE_WORDS: Record<State["name"], string> = {
  queued: "Setting up",
  working: "Building",
  checking: "Checking",
  ready: "Ready",
  "needs-you": "Needs you",
  cancelled: "Cancelled",
};

export const isInProgress = ({ state }: Run) =>
  state.name === "queued" || state.name === "working" || state.name === "checking";

export function useRuns() {
  const [runs, setRuns] = useState<Run[]>();
  const [error, setError] = useState<string>();
  // The slow pace is enough to notice a run that was started elsewhere.
  const every = runs?.some(isInProgress) ? 2000 : 10_000;
  useEffect(
    () => poll(
      fetchRuns,
      (value) => { setRuns(value); setError(undefined); },
      (reason) => setError(reason.message),
      every,
    ),
    [every],
  );
  /** Shows the newest state of a run, or a run that has just started, without waiting for the next poll. */
  const replace = (run: Run) => setRuns((all) => (
    all?.some((old) => old.id === run.id) ? all.map((old) => (old.id === run.id ? run : old)) : [run, ...(all ?? [])]
  ));
  const remove = (id: string) => setRuns((all) => all?.filter((run) => run.id !== id));
  return { runs, error, replace, remove };
}

export type ReviewLoad =
  | { status: "unfinished" }
  | { status: "loading" }
  | { status: "loaded"; review: Review }
  | { status: "failed"; message: string };

export function useReview(run: Run): ReviewLoad {
  const [load, setLoad] = useState<ReviewLoad>({ status: "loading" });
  const isFinished = !isInProgress(run);
  const { id } = run;
  useEffect(() => {
    if (!isFinished) return;
    const stop = poll(
      () => fetchReview(id),
      (review) => setLoad({ status: "loaded", review }),
      (reason) => setLoad({ status: "failed", message: reason.message }),
      undefined,
    );
    return () => { stop(); setLoad({ status: "loading" }); };
  }, [id, isFinished]);
  return isFinished ? load : { status: "unfinished" };
}

export function useActivity(run: Run) {
  const [items, setItems] = useState<Activity[]>([]);
  const [error, setError] = useState<string>();
  const next = useRef(0);
  const { id } = run;
  const state = run.state.name;
  // A change of state reads once more, so the last lines of the agent are not missed.
  useEffect(
    () => poll(
      () => fetchActivity(id, next.current),
      (page) => {
        next.current = page.next;
        setError(undefined);
        if (page.items.length > 0) setItems((old) => [...old, ...page.items]);
      },
      (reason) => setError(reason.message),
      state === "working" ? 1000 : undefined,
    ),
    [id, state],
  );
  return { items, error };
}

/** The report and the demo. Read again whenever the run reaches another state. */
export function useResults(run: Run) {
  const [results, setResults] = useState<Results>();
  const isFinished = !isInProgress(run);
  const { id } = run;
  useEffect(() => {
    if (!isFinished) return;
    let isCurrent = true;
    fetchResults(id).then((results) => { if (isCurrent) setResults(results); }, () => { /* The checks still show. */ });
    return () => { isCurrent = false; };
  }, [id, isFinished]);
  return [isFinished ? results : undefined, setResults] as const;
}
