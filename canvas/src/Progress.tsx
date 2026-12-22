import { useEffect, useState } from "react";
import type { Step } from "./api";
import { duration } from "./duration";

/** The checks of a run while they happen. Only the clock ticks here; the steps come with the run. */
export function Progress({ steps }: { steps: Step[] }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return (
    <ul className="progress" aria-label="Checks right now">{steps.map(({ name, started, done }, index) => (
      <li key={index} data-running={!done}>
        {done ? <b className={done.passed ? "passed" : "failed"}>{done.passed ? "Passed" : "Failed"}</b> : <span>Running</span>}
        <span>{name}</span>
        <span>{duration(done ? done.seconds : Math.max(0, now - started) / 1000)}</span>
      </li>
    ))}</ul>
  );
}
