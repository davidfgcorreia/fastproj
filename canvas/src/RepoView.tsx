import { useMemo, useState } from "react";
import type { Graph } from "./api";
import { Details } from "./Details";
import { FocusBar, Start, useFocus } from "./Focus";
import { GraphCanvas } from "./GraphCanvas";
import type { Selection } from "./selection";
import { visualOnly, without, withoutShared } from "./simplify";
import { Source } from "./Source";

export function RepoView({ graph, showKinds }: { graph: Graph; showKinds: boolean }) {
  const [selection, setSelection] = useState<Selection>();
  const [showsAll, setShowsAll] = useState(false);
  const hidden = useMemo(() => visualOnly(graph), [graph]);
  const [showsShared, setShowsShared] = useState(false);
  const shared = useMemo(() => graph.links.filter((link) => link.shared), [graph]);
  const useful = useMemo(() => {
    const chosen = showsAll ? graph : without(graph, hidden);
    return showsShared ? chosen : withoutShared(chosen);
  }, [graph, hidden, showsAll, showsShared]);
  const view = useFocus(useful, []);
  const choose = (id: string) => { view.focus(id); setSelection({ type: "node", id }); };
  return (
    <main>
      <section aria-label="Code graph">
        <div className="float">
          <FocusBar graph={useful} view={view} onFocus={(id) => setSelection({ type: "node", id })} />
          {hidden.size > 0 && (
            <label>
              <input type="checkbox" checked={showsAll} onChange={(event) => setShowsAll(event.target.checked)} />
              Show {hidden.size} components that only draw something
            </label>
          )}
          {shared.length > 0 && (
            <label>
              <input type="checkbox" checked={showsShared} onChange={(event) => setShowsShared(event.target.checked)} />
              Show {shared.length} links that many blocks have, through {[...new Set(shared.map((link) => link.shared))].slice(0, 3).join(", ")}
            </label>
          )}
        </div>
        {view.shown.nodes.length > 0
          ? <GraphCanvas graph={view.shown} showKinds={showKinds} selection={selection} onSelect={setSelection} />
          : view.isLarge && <Start graph={useful} onFocus={choose} />}
        {graph.nodes.length === 0 && <p className="message">No pages, endpoints or tables found. Try the Files view.</p>}
      </section>
      <aside>
        {selection && selection.type !== "file" ? <>
          {selection.type === "node" && view.id !== selection.id && (
            <button className="action" onClick={() => view.focus(selection.id)}>Show only its path</button>
          )}
          <Details selection={selection} graph={graph} code={{ type: "repo" }} onSelect={setSelection} />
        </> : <>
          <h2>Select a block or a link</h2>
          <p>Every link opens the lines of code that prove it.</p>
          {graph.unresolved.length > 0 && <>
            <h3>Requests with no known target</h3>
            <p>The address is only known at runtime, or belongs to an outside service.</p>
            {graph.unresolved.map((call) => <Source key={`${call.file}:${call.line}`} title={call.expression} location={call} />)}
          </>}
        </>}
      </aside>
    </main>
  );
}
