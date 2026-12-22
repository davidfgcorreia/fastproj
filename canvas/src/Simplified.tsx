import { useMemo, useState } from "react";
import type { ShownGraph } from "./GraphCanvas";
import { hasChanged, visualOnly, without, withoutShared } from "./simplify";

/** Leaves out what hides the picture, and says so. `kept` are blocks that always stay. */
export function useSimplified<G extends ShownGraph>(whole: G, kept: string[] = []) {
  const [showsVisual, setShowsVisual] = useState(false);
  const [showsShared, setShowsShared] = useState(false);
  const key = kept.join("\n");
  const visual = useMemo(() => visualOnly(whole, key.split("\n")), [whole, key]);
  const shared = useMemo(() => whole.links.filter((link) => link.shared && !hasChanged(link)), [whole]);
  const graph = useMemo(() => {
    const chosen = showsVisual ? whole : without(whole, visual);
    return showsShared ? chosen : withoutShared(chosen);
  }, [whole, visual, showsVisual, showsShared]);
  const notice = (
    <>
      {visual.size > 0 && (
        <label>
          <input type="checkbox" checked={showsVisual} onChange={(event) => setShowsVisual(event.target.checked)} />
          Show {visual.size} {visual.size === 1 ? "component" : "components"} that only {visual.size === 1 ? "draws" : "draw"} something
        </label>
      )}
      {shared.length > 0 && (
        <label>
          <input type="checkbox" checked={showsShared} onChange={(event) => setShowsShared(event.target.checked)} />
          Show {shared.length} links that many blocks have, through {[...new Set(shared.map((link) => link.shared))].slice(0, 3).join(", ")}
        </label>
      )}
    </>
  );
  return { graph, notice };
}
