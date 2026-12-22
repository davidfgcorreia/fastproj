import { useEffect, useMemo, useState } from "react";
import { type Graph, type Run, startPreview } from "./api";
import { idOf } from "./design/model";
import { Details } from "./Details";
import { Diff } from "./Diff";
import { Find } from "./Focus";
import { useGallery } from "./gallery";
import type { ShownGraph } from "./GraphCanvas";
import { useLivePages } from "./live";
import { MapCanvas } from "./MapCanvas";
import { useNotes } from "./notes";
import { plan, presence } from "./presence";
import { RunPanel } from "./RunPanel";
import { isInProgress, useActivity, useResults, useReview } from "./runs";
import type { Selection } from "./selection";
import { useSimplified } from "./Simplified";
import { hasChanged } from "./simplify";

const NOTHING: ShownGraph = { nodes: [], links: [] };
/** The blocks that changed. When only links did, the blocks at their ends. */
const touched = ({ nodes, links }: ShownGraph) => {
  const own = nodes.filter(hasChanged).map((node) => node.id);
  return own.length > 0 ? own : [...new Set(links.filter(hasChanged).flatMap((link) => [link.from, link.to]))];
};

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
  // Pictures are of the code from before. An agent may be using the app now, so none are taken here.
  const { drawn } = useGallery(false);
  const shown = useMemo(() => ({ findings, presence: review ? undefined : present }), [findings, review, present]);
  const [target, setTarget] = useState<{ ids: string[]; count: number }>();
  const lookAt = (ids: string[]) => setTarget((old) => ({ ids, count: (old?.count ?? 0) + 1 }));
  const goTo = (id: string) => { setSelection({ type: "node", id }); lookAt([id]); };
  // What changed is in view when the run opens, and again when its work can be read.
  useEffect(() => {
    if (load.status !== "loading" && whole) lookAt(touched(whole));
  }, [load.status]);
  const files = review?.files;
  const diff = selection?.type === "file" ? files?.find((diff) => diff.file === selection.file) : undefined;

  return (
    <main>
      <section className="framed" aria-label="Map of what changed">
        <div className="bar">
          {graph && <Find graph={graph} onChoose={goTo} />}
          {whole && touched(whole).length > 0 && <button className="action" onClick={() => lookAt(touched(whole))}>Show what {review ? "changed" : "is planned"}</button>}
          {simplified.notice}
        </div>
        {load.status === "loading" && <p className="message">Reading the changes…</p>}
        {load.status === "failed" && (
          <div className="message"><h1>Could not read the changes</h1><pre role="alert">{load.message}</pre></div>
        )}
        {graph && graph.nodes.length > 0 && (
          <MapCanvas graph={graph} drawn={drawn} live={live} selection={selection} onSelect={setSelection} target={target} review={shown} />
        )}
      </section>
      {/* Hidden rather than removed, so a half-written message and open check output survive a look at a diff. */}
      <aside hidden={selection !== undefined}>
        <RunPanel
          run={run} notes={notes} files={files} reached={review?.reached ?? []} activity={activity} results={results} onResults={setResults} onChange={onChange} onDeleted={onDeleted}
          onOpenFile={(file) => setSelection({ type: "file", file })}
          onOpenBlock={goTo}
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
