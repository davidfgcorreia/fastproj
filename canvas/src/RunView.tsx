import { useEffect, useMemo, useState } from "react";
import { type Graph, type Run, startPreview } from "./api";
import { idOf } from "./design/model";
import { AreaPanel } from "./AreaPanel";
import { Decide } from "./Decide";
import { Details } from "./Details";
import { Diff } from "./Diff";
import { Find } from "./Find";
import { type Drawn, useGallery, useLooks } from "./gallery";
import { useLivePages } from "./live";
import { MapCanvas } from "./MapCanvas";
import { useNotes } from "./notes";
import { plan, presence } from "./presence";
import { RunPanel } from "./RunPanel";
import { useActivity, useResults, useReview } from "./runs";
import { isInProgress } from "./states";
import type { Selection } from "./selection";
import { useSimplified } from "./Simplified";
import type { ShownGraph } from "./simplify";

const NOTHING: ShownGraph = { nodes: [], links: [] };
/** A block in the app, before and after the change when both are known. */
function Looks({ label, before, after }: { label: string; before: Drawn | undefined; after: Drawn | undefined }) {
  return (
    <>
      {before && <figure>{after && <figcaption>Before</figcaption>}<img className="drawn" src={before.url} alt={`${label} before the change`} /></figure>}
      {after && <figure>{before && <figcaption>After</figcaption>}<img className="drawn" src={after.url} alt={`${label} after the change`} /></figure>}
    </>
  );
}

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
  // What was built stays in the row it was designed in.
  const whole = useMemo<ShownGraph | undefined>(() => {
    const graph = load.status === "unfinished" ? planned : review;
    const rows = new Map(run.design.blocks.map((block) => [idOf(block), block.flow]));
    return graph && { ...graph, nodes: graph.nodes.map((node) => ({ ...node, flow: rows.get(node.id) ?? node.flow })) };
  }, [load.status, planned, review, run.design]);
  const simplified = useSimplified(whole ?? NOTHING);
  const graph = whole && simplified.graph;
  // Those of the project are of the code from before. An agent may be using the app now, so none are taken here.
  const { drawn: usual } = useGallery(false);
  const { before, after } = useLooks(run.id, results?.report);
  const drawn = useMemo(() => {
    const drawn = new Map([...usual, ...before]);
    // Without a picture from the same moment, the two would show different data.
    for (const id of after.keys()) if (!before.has(id)) drawn.delete(id);
    return drawn;
  }, [usual, before, after]);
  const reached = useMemo(() => new Set(review?.reached.map(({ page }) => page)), [review]);
  const shown = useMemo(() => ({ findings, reached, presence: review ? undefined : present }), [findings, reached, review, present]);
  const [target, setTarget] = useState<{ ids: string[]; count: number }>();
  const lookAt = (ids: string[]) => setTarget((old) => ({ ids, count: (old?.count ?? 0) + 1 }));
  const goTo = (id: string) => { setSelection({ type: "node", id }); lookAt([id]); };
  const showAll = () => { setSelection(undefined); if (graph) lookAt(graph.nodes.map(({ id }) => id)); };
  /** Opens the page of the demo in its place on the map. */
  const tryPage = (path: string) => {
    const [address = path] = path.split(/[?#]/);
    const isAt = ({ label }: { label: string }) => new RegExp(`^${label.split(/:\w+|\{\w+\}/).map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("[^/]+")}/?$`).test(address);
    const pages = whole?.nodes.filter((node) => node.kind === "page" && node.change !== "removed") ?? [];
    const page = pages.find(({ label }) => label === address) ?? pages.find(isAt) ?? pages[0];
    if (!page) return;
    lookAt([page.id]);
    live.controls(page).open(address);
  };
  const files = review?.files;
  const diff = selection?.type === "file" ? files?.find((diff) => diff.file === selection.file) : undefined;

  return (
    <main>
      <section className="framed" aria-label="Map of what changed">
        <div className="bar">
          {graph && <Find graph={graph} onChoose={goTo} />}
          {graph && <button className="action" onClick={showAll}>Whole project</button>}
          {simplified.notice}
        </div>
        {load.status === "loading" && <p className="message">Reading the changes…</p>}
        {load.status === "failed" && (
          <div className="message"><h1>Could not read the changes</h1><pre role="alert">{load.message}</pre></div>
        )}
        {graph && graph.nodes.length > 0 && (
          <MapCanvas graph={graph} drawn={drawn} after={after} live={live} selection={selection} onSelect={setSelection} target={target} review={shown} onArea={(area) => setSelection({ type: "area", ...area })} />
        )}
      </section>
      {/* Hidden rather than removed, so a half-written message and open check output survive a look at a diff. */}
      <aside className="docked" hidden={selection !== undefined}>
        <div className="scroll"><RunPanel
          onTry={review && review.nodes.some(({ kind }) => kind === "page") ? tryPage : undefined}
          run={run} notes={notes} files={files} reached={review?.reached ?? []} activity={activity} results={results} onResults={setResults} onChange={onChange} onDeleted={onDeleted}
          onOpenFile={(file) => setSelection({ type: "file", file })}
          onOpenBlock={goTo}
        /></div>
        <Decide run={run} results={results} onChange={onChange} onResults={setResults} />
      </aside>
      {selection && (
        <aside key={JSON.stringify(selection)}>
          <button className="action" onClick={() => setSelection(undefined)}>Back to the review</button>
          {whole && selection.type === "area" && (
            <AreaPanel area={selection} graph={whole} findings={findings} reached={review?.reached ?? []} onBlock={goTo} onLink={(id) => setSelection({ type: "link", id })} onOpenFile={(file) => setSelection({ type: "file", file })} />
          )}
          {diff && <Diff diff={diff} findings={findings} notes={notes} />}
          {whole && (selection.type === "node" || selection.type === "link") && (
            <Details picture={<Looks label={whole.nodes.find(({ id }) => id === selection.id)?.label ?? ""} before={drawn.get(selection.id)} after={after.get(selection.id)} />} selection={selection} graph={whole} code={{ type: "run", files: files ?? [], findings, notes }} onSelect={setSelection} />
          )}
        </aside>
      )}
    </main>
  );
}
