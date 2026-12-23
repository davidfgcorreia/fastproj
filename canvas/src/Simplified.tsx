import { useMemo, useState } from "react";
import { Icon } from "./Icons";
import { Menu } from "./Menu";
import type { ShownGraph } from "./simplify";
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
  const hidden = (showsVisual ? 0 : visual.size) + (showsShared ? 0 : shared.length);
  const notice = visual.size + shared.length > 0 && (
    <Menu className="action plain" title="What the map leaves out" label={<><Icon name="options" />Display{hidden > 0 && <small>{hidden} small things hidden</small>}</>}>
      <div className="options">
        {visual.size > 0 && (
          <label><input type="checkbox" checked={showsVisual} onChange={(event) => setShowsVisual(event.target.checked)} /><span>Purely visual components<small>{visual.size} that load no data, such as buttons and icons</small></span></label>
        )}
        {shared.length > 0 && (
          <label><input type="checkbox" checked={showsShared} onChange={(event) => setShowsShared(event.target.checked)} /><span>Links that almost everything has<small>{shared.length} through {[...new Set(shared.map((link) => link.shared))].slice(0, 3).join(", ")}</small></span></label>
        )}
      </div>
    </Menu>
  );
  return { graph, notice };
}
