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
import { estimate } from "./design/estimate";
import { plan, presence, touched } from "./presence";
import { PointPanel } from "./PointPanel";
import { go } from "./route";
import { RunPanel } from "./RunPanel";
import { useActivity, useNewSince, useResults, useReview } from "./runs";
import { isInProgress } from "./states";
import type { Selection } from "./selection";
import { TrailPanel } from "./TrailPanel";
import { useBack } from "./useBack";
import { learn } from "./learned";
import { useSimplified } from "./Simplified";
import { hasChanged, type ShownGraph } from "./simplify";
import { onlyNew } from "./since";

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

export function RunView({ run, runs, repoGraph, onChange, onDeleted }: {
  run: Run;
  /** All of them, for what one usually costs. */
  runs: Run[];
  repoGraph: Graph;
  onChange: (run: Run) => void;
  onDeleted: (id: string) => void;
}) {
  const [selection, choose] = useState<Selection>();
  const [following, setFollowing] = useState<string>();
  const [trail, setTrail] = useState<string[]>();
  const setSelection = (selection: Selection | undefined) => { setFollowing(undefined); setTrail(undefined); choose(selection); };
  const load = useReview(run);
  const activity = useActivity(run);
  const live = useLivePages(() => startPreview(run.id), !isInProgress(run), true);
  const [results, setResults] = useResults(run);
  const allNotes = useNotes(run.id);
  // Nothing can be sent while the agent works, and the lines still move.
  const notes = isInProgress(run) ? undefined : allNotes;
  const findings = useMemo(() => results?.findings?.items.filter(({ status }) => status === "open") ?? [], [results]);
  const news = useNewSince(run, load.status === "loaded");
  const [showsAll, setShowsAll] = useState(false);
  const review = useMemo(() => {
    if (load.status !== "loaded") return undefined;
    return news && !showsAll ? onlyNew(load.review, news) : load.review;
  }, [load, news, showsAll]);
  const drawnUp = useMemo(() => plan(repoGraph, run.design), [repoGraph, run.design]);
  const planned = useMemo(() => touched(drawnUp, activity.items, run.workspace), [drawnUp, activity.items, run.workspace]);
  const present = useMemo(() => presence(activity.items, planned, run.workspace), [activity.items, planned, run.workspace]);
  // What was built stays in the row it was designed in.
  const whole = useMemo<ShownGraph | undefined>(() => {
    const graph = load.status === "unfinished" ? planned : review;
    const rows = new Map(run.design.blocks.map((block) => [idOf(block), block.flow]));
    return graph && { ...graph, nodes: graph.nodes.map((node) => ({ ...node, flow: rows.get(node.id) ?? node.flow })) };
  }, [load.status, planned, review, run.design]);
  const simplified = useSimplified(whole ?? NOTHING, trail);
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
  useBack(showAll);
  const isBuilt = !isInProgress(run) && !run.source;
  useEffect(() => { if (isBuilt) learn("looked"); }, [isBuilt]);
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
  const lastWords = activity.items.flatMap((item) => (item.type === "said" && item.agent === null ? [item.text] : [])).at(-1);
  const isOffMap = graph?.nodes.length === 0;
  const diff = selection?.type === "file" ? files?.find((diff) => diff.file === selection.file) : undefined;

  return (
    <main>
      <section className="framed" aria-label="Map of what changed">
        <div className="bar">
          {news && (
            <span className="switch" role="group" aria-label="Which changes">
              <button aria-pressed={!showsAll} title={`What changed since you looked at it on ${new Date(news.since).toLocaleString()}`} onClick={() => setShowsAll(false)}>New since your last look</button>
              <button aria-pressed={showsAll} onClick={() => setShowsAll(true)}>All changes</button>
            </span>
          )}
          {graph && !isOffMap && <Find graph={graph} onChoose={goTo} />}
          {graph && !isOffMap && <button className="action" onClick={showAll}>Whole project</button>}
          {run.attempt && <button className="action" onClick={() => go({ type: "attempts", id: run.attempt?.group })}>{run.attempt.rounds ? "All rounds" : "Compare the ways"}</button>}
          {simplified.notice}
        </div>
        {load.status === "loading" && <p className="message">Reading the changes…</p>}
        {load.status === "failed" && (
          <div className="message"><h1>Could not read the changes</h1><pre role="alert">{load.message}</pre></div>
        )}
        {review && isOffMap && files?.length === 0 && (
          <div className="message">
            <h1>No file was changed</h1>
            {lastWords && <><p className="quiet">The last thing the agent said:</p><p className="spoken">{lastWords}</p></>}
          </div>
        )}
        {review && isOffMap && files && files.length > 0 && (
          <div className="diffs">
            <p className="quiet">This does not touch a page, an endpoint or anything else on the map. These are the changed files.</p>
            {files.map((diff) => <Diff key={diff.file} diff={diff} findings={findings} notes={notes} />)}
          </div>
        )}
        {graph && graph.nodes.length > 0 && (
          <MapCanvas name={run.id} graph={graph} drawn={drawn} after={after} live={live} selection={selection} onSelect={setSelection} target={target} trail={trail} review={shown} onArea={(area) => setSelection({ type: "area", ...area })} />
        )}
      </section>
      {/* Hidden rather than removed, so a half-written message and open check output survive a look at a diff. */}
      <aside className="docked" hidden={selection !== undefined || live.pointed !== undefined}>
        <div className="scroll"><RunPanel
          onTry={review && review.nodes.some(({ kind }) => kind === "page") ? tryPage : undefined}
          isOnlyNew={news !== undefined && !showsAll}
          run={run} usual={isInProgress(run) ? estimate(runs, 1) : undefined} notes={notes} files={files} reached={review?.reached ?? []} activity={activity} results={results} onResults={setResults} onChange={onChange} onDeleted={onDeleted}
          onOpenFile={(file) => setSelection({ type: "file", file })}
          onOpenBlock={goTo}
          tables={review?.nodes.filter(({ kind, change }) => kind === "table" && hasChanged({ change })).map(({ label }) => label) ?? []}
        /></div>
        <Decide run={run} results={results} isEmpty={files?.length === 0} onChange={onChange} onResults={setResults} />
      </aside>
      {live.pointed && whole && (
        <aside>
          <PointPanel key={live.pointed.count} pointed={live.pointed} graph={whole} run={run} onSent={(run) => { live.clearPointed(); onChange(run); }} onClose={live.clearPointed} />
        </aside>
      )}
      {selection && !live.pointed && (
        <aside key={JSON.stringify(selection)}>
          <button className="action" onClick={() => setSelection(undefined)}>Back to the review</button>
          {whole && selection.type === "area" && (
            <AreaPanel area={selection} graph={whole} findings={findings} reached={review?.reached ?? []} onBlock={goTo} onLink={(id) => setSelection({ type: "link", id })} onOpenFile={(file) => setSelection({ type: "file", file })} />
          )}
          {diff && <Diff diff={diff} findings={findings} notes={notes} />}
          {whole && following && (
            <TrailPanel id={following} graph={whole} code={{ type: "run", files: files ?? [], findings, notes }} onTrail={(blocks) => { setTrail(blocks); lookAt(blocks); }} onOpen={goTo} onClose={() => goTo(following)} />
          )}
          {whole && !following && (selection.type === "node" || selection.type === "link") && (
            <Details picture={<Looks label={whole.nodes.find(({ id }) => id === selection.id)?.label ?? ""} before={drawn.get(selection.id)} after={after.get(selection.id)} />} selection={selection} graph={whole} code={{ type: "run", files: files ?? [], findings, notes }} onSelect={setSelection} onFollow={setFollowing} />
          )}
        </aside>
      )}
    </main>
  );
}
