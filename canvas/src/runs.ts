import { useEffect, useRef, useState } from "react";
import { type Activity, fetchActivity, fetchReview, fetchRuns, type Review, type Run, type State } from "./api";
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
  const replace = (run: Run) => setRuns((all) => all?.map((old) => (old.id === run.id ? run : old)));
  return { runs, error, replace };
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
