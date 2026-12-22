import { useState } from "react";
import type { Graph } from "./api";
import { Details } from "./Details";
import { FocusBar, Start, useFocus } from "./Focus";
import { GraphCanvas } from "./GraphCanvas";
import type { Selection } from "./selection";
import { useSimplified } from "./Simplified";
import { Source } from "./Source";

export function RepoView({ graph, showKinds }: { graph: Graph; showKinds: boolean }) {
  const [selection, setSelection] = useState<Selection>();
  const { graph: useful, notice } = useSimplified(graph);
  const view = useFocus(useful, []);
  const choose = (id: string) => { view.focus(id); setSelection({ type: "node", id }); };
  return (
    <main>
      <section aria-label="Code graph">
        <div className="float">
          <FocusBar graph={useful} view={view} onFocus={(id) => setSelection({ type: "node", id })} />
          {notice}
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
