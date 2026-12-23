import { useState } from "react";
import { type Obstacle, type PageSpeed, resumeRun, type Run } from "./api";
import { obstaclesOf, requestFor } from "./hindering";
import { isInProgress } from "./states";

const WORDS: Record<Obstacle["kind"], string> = {
  contrast: "Hard to read",
  name: "Says nothing to a screen reader",
  label: "Does not say what to fill in",
  picture: "A picture without a description",
  cut: "Wider than a phone",
};

/** What makes the changed pages hard to use for somebody who sees badly, listens to the page, or uses a phone. */
export function Obstacles({ run, pages, onChange }: { run: Run; pages: PageSpeed[]; onChange: (run: Run) => void }) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  // Reports from before this was checked.
  if (!pages.some(({ obstacles }) => obstacles)) return null;
  const { made, old } = obstaclesOf(pages);
  const list = (all: typeof made) => (
    <ul className="obstacles">{all.map(({ obstacle, paths }) => (
      <li key={`${obstacle.kind} ${obstacle.what}`}>
        <b>{obstacle.what}</b>
        <small>{WORDS[obstacle.kind]}{obstacle.detail && `. ${obstacle.detail}`}</small>
        <small className="quiet">{paths.join(", ")}{obstacle.is_only_on_phone && ", on a phone"}</small>
      </li>
    ))}</ul>
  );
  const send = () => {
    setIsBusy(true);
    setError(undefined);
    resumeRun(run.id, requestFor(made)).then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };
  return (
    <>
      <h3>Usable by everyone</h3>
      {made.length === 0 && <p className="quiet">{old.length === 0 ? "No text that is hard to read, no unnamed button or field, and nothing cut off on a phone." : "This change adds no new problem."}</p>}
      {made.length > 0 && <>
        {list(made)}
        {!isInProgress(run) && !run.part?.ticket && <button className="action" disabled={isBusy} onClick={send}>{isBusy ? "Sending…" : `Let the agent fix ${made.length === 1 ? "this" : `these ${made.length}`}`}</button>}
        {error && <p role="alert">{error}</p>}
      </>}
      {old.length > 0 && <details><summary>{old.length} {old.length === 1 ? "was" : "were"} there before</summary>{list(old)}</details>}
    </>
  );
}
