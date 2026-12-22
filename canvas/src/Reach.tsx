import { useEffect, useState } from "react";
import { fetchReach, type Reached } from "./api";

const name = (id: string) => id.slice(id.indexOf(":") + 1);
const FIRST = 8;

/** The ends tell the most. */
function chain(through: string[]): string {
  const names = through.map(name);
  return (names.length > 4 ? [names[0], names[1], `${names.length - 3} more`, names.at(-1)] : names).join(" → ");
}

export function ReachList({ reached, onOpen }: { reached: Reached[]; onOpen: (page: string) => void }) {
  const [showsAll, setShowsAll] = useState(false);
  const shown = showsAll ? reached : reached.slice(0, FIRST);
  return (
    <>
      <ul>{shown.map(({ page, why, through }) => (
        <li key={page}>
          <button title={through.map(name).join(" → ")} onClick={() => onOpen(page)}>
            {name(page)}<small className="quiet">{why === "data" ? "shows its data: " : "through "}{chain(through)}</small>
          </button>
        </li>
      ))}</ul>
      {shown.length < reached.length && (
        <button className="action" onClick={() => setShowsAll(true)}>Show {reached.length - shown.length} more</button>
      )}
    </>
  );
}

/** The pages that can notice a change of this block. */
export function Reach({ block, onOpen }: { block: string; onOpen: (page: string) => void }) {
  const [reached, setReached] = useState<Reached[]>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    let isCurrent = true;
    fetchReach(block).then(
      (value) => { if (isCurrent) setReached(value); },
      (reason: Error) => { if (isCurrent) setError(reason.message); },
    );
    return () => { isCurrent = false; };
  }, [block]);
  if (error) return <p role="alert">{error}</p>;
  if (!reached) return null;
  if (reached.length === 0) return <p className="quiet">No other page in the graph can notice a change here.</p>;
  return (
    <>
      <h3>{reached.length === 1 ? "1 page" : `${reached.length} pages`} can notice a change here</h3>
      <ReachList reached={reached} onOpen={onOpen} />
    </>
  );
}
