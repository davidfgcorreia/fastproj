import { useEffect, useRef, useState } from "react";
import { type Activity, fetchActivity, fetchReview, fetchRuns, fetchResults, lookAt, type News, type Results, type Review, type Run } from "./api";
import { poll } from "./poll";
import { isInProgress } from "./states";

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

/** What changed in a run since the user looked at an earlier version. Only counts as a look when they can see the page. */
export function useNewSince(run: Run, isLoaded: boolean): News | undefined {
  const [news, setNews] = useState<News>();
  const { id } = run;
  const isReady = isLoaded && !isInProgress(run);
  useEffect(() => {
    if (!isReady) { setNews(undefined); return; }
    let isCurrent = true;
    const look = () => {
      if (document.visibilityState !== "visible") return;
      document.removeEventListener("visibilitychange", look);
      lookAt(id).then((news) => { if (isCurrent && news && news.files.length > 0) setNews(news); }, () => { /* The whole review still shows. */ });
    };
    document.addEventListener("visibilitychange", look);
    look();
    return () => { isCurrent = false; document.removeEventListener("visibilitychange", look); };
  }, [id, isReady]);
  return news;
}
