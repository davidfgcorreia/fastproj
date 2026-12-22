import { useMemo, useState } from "react";
import type { Graph } from "./api";
import { Details } from "./Details";
import { GraphCanvas } from "./GraphCanvas";
import type { Selection } from "./selection";
import { visualOnly, without } from "./simplify";
import { Source } from "./Source";

export function RepoView({ graph, showKinds }: { graph: Graph; showKinds: boolean }) {
  const [selection, setSelection] = useState<Selection>();
  const [showsAll, setShowsAll] = useState(false);
  const hidden = useMemo(() => visualOnly(graph), [graph]);
  const shown = useMemo(() => (showsAll ? graph : without(graph, hidden)), [graph, hidden, showsAll]);
  return (
    <main>
      <section aria-label="Code graph">
        {hidden.size > 0 && (
          <label className="float">
            <input type="checkbox" checked={showsAll} onChange={(event) => setShowsAll(event.target.checked)} />
            Show {hidden.size} components that only draw something
          </label>
        )}
        <GraphCanvas graph={shown} showKinds={showKinds} selection={selection} onSelect={setSelection} />
        {graph.nodes.length === 0 && <p className="message">No pages, endpoints or tables found. Try the Files view.</p>}
      </section>
      <aside>
        {selection && selection.type !== "file" ? (
          <Details selection={selection} graph={graph} code={{ type: "repo" }} onSelect={setSelection} />
        ) : <>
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
