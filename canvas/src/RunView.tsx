import { useMemo, useState } from "react";
import { type Graph, type Run, startPreview } from "./api";
import { Details } from "./Details";
import { Diff } from "./Diff";
import { FocusBar, Start, useFocus } from "./Focus";
import { GraphCanvas, type ShownGraph } from "./GraphCanvas";
import { useLivePages } from "./live";
import { useNotes } from "./notes";
import { plan, presence } from "./presence";
import { RunPanel } from "./RunPanel";
import { isInProgress, useActivity, useResults, useReview } from "./runs";
import type { Selection } from "./selection";
import { useSimplified } from "./Simplified";
import { hasChanged } from "./simplify";

const NOTHING: ShownGraph = { nodes: [], links: [] };
const touched = ({ nodes, links }: ShownGraph) => [
  ...new Set([...nodes.filter(hasChanged).map((node) => node.id), ...links.filter(hasChanged).flatMap((link) => [link.from, link.to])]),
];

export function RunView({ run, repoGraph, onChange, onDeleted }: {
  run: Run;
  repoGraph: Graph;
  onChange: (run: Run) => void;
  onDeleted: (id: string) => void;
}) {
  const [selection, setSelection] = useState<Selection>();
  const load = useReview(run);
  const activity = useActivity(run);
  const live = useLivePages(() => startPreview(run.id), !isInProgress(run));
  const [results, setResults] = useResults(run);
  const allNotes = useNotes(run.id);
  // Nothing can be sent while the agent works, and the lines still move.
  const notes = isInProgress(run) ? undefined : allNotes;
  const findings = useMemo(() => results?.findings?.items.filter(({ status }) => status === "open") ?? [], [results]);
  const review = load.status === "loaded" ? load.review : undefined;
  const planned = useMemo(() => plan(repoGraph, run.design), [repoGraph, run.design]);
  const present = useMemo(() => presence(activity.items, planned, run.workspace), [activity.items, planned, run.workspace]);
  const whole: ShownGraph | undefined = load.status === "unfinished" ? planned : review;
  const simplified = useSimplified(whole ?? NOTHING);
  const graph = whole && simplified.graph;
  const view = useFocus(simplified.graph, useMemo(() => touched(simplified.graph), [simplified.graph]));
  const files = review?.files;
  const diff = selection?.type === "file" ? files?.find((diff) => diff.file === selection.file) : undefined;

  return (
    <main>
      <section aria-label="Code graph">
        {load.status === "loading" && <p className="message">Reading the changes…</p>}
        {load.status === "failed" && (
          <div className="message"><h1>Could not read the changes</h1><pre role="alert">{load.message}</pre></div>
        )}
        {graph && <div className="float"><FocusBar graph={graph} view={view} onFocus={(id) => setSelection({ type: "node", id })} />{simplified.notice}</div>}
        {graph && graph.nodes.length > 0 && view.shown.nodes.length === 0 && <Start graph={graph} onFocus={view.focus} />}
        {graph && view.shown.nodes.length > 0 && (
          <GraphCanvas
            key={review ? "review" : "repo"} graph={view.shown} showKinds selection={selection}
            onSelect={setSelection} live={review && live} findings={findings} presence={review ? undefined : present}
          />
        )}
      </section>
      {/* Hidden rather than removed, so a half-written message and open check output survive a look at a diff. */}
      <aside hidden={selection !== undefined}>
        <RunPanel
          run={run} notes={notes} files={files} reached={review?.reached ?? []} activity={activity} results={results} onResults={setResults} onChange={onChange} onDeleted={onDeleted}
          onOpenFile={(file) => setSelection({ type: "file", file })}
          onOpenBlock={(id) => { view.focus(id); setSelection({ type: "node", id }); }}
        />
      </aside>
      {selection && (
        <aside key={JSON.stringify(selection)}>
          <button className="action" onClick={() => setSelection(undefined)}>Back to run</button>
          {diff && <Diff diff={diff} findings={findings} notes={notes} />}
          {whole && selection.type !== "file" && (
            <Details selection={selection} graph={whole} code={{ type: "run", files: files ?? [], findings, notes }} onSelect={setSelection} />
          )}
        </aside>
      )}
    </main>
  );
}
