import { useMemo, useState } from "react";
import { type Graph, type Run, startRepoPreview } from "./api";
import { Details } from "./Details";
import { Find } from "./Find";
import { useGallery } from "./gallery";
import { useLivePages } from "./live";
import { MapCanvas } from "./MapCanvas";
import { ModeSwitch } from "./ModeSwitch";
import { PointPanel } from "./PointPanel";
import { go } from "./route";
import type { Selection } from "./selection";
import { useSimplified } from "./Simplified";
import { Source } from "./Source";
import { TrailPanel } from "./TrailPanel";

export function ArchitectureView({ graph, onStarted }: { graph: Graph; onStarted: (run: Run) => void }) {
  const [selection, setSelection] = useState<Selection>();
  const [target, setTarget] = useState<{ ids: string[]; count: number }>();
  const [following, setFollowing] = useState<string>();
  const [trail, setTrail] = useState<string[]>();
  const follow = (blocks: string[]) => {
    setTrail(blocks);
    setTarget((old) => ({ ids: blocks, count: (old?.count ?? 0) + 1 }));
  };
  const select = (selection: Selection | undefined) => { setFollowing(undefined); setTrail(undefined); setSelection(selection); };
  const { graph: useful, notice } = useSimplified(graph, trail);
  const { drawn, gallery, error, start } = useGallery();
  const live = useLivePages(startRepoPreview, true, true);
  const goTo = (id: string) => {
    select({ type: "node", id });
    setTarget((old) => ({ ids: [id], count: (old?.count ?? 0) + 1 }));
  };
  const picture = selection?.type === "node" ? drawn.get(selection.id) : undefined;
  const page = useMemo(() => graph.nodes.find((node) => node.kind === "page" && drawn.get(node.id)?.page === picture?.page), [graph, drawn, picture]);
  const hasPages = graph.nodes.some((node) => node.kind === "page");
  return (
    <main>
      <section className="framed" aria-label="Map of the app">
        <div className="bar">
          <ModeSwitch mode="view" />
          <Find graph={useful} onChoose={goTo} />
          {notice}
          {hasPages && gallery && (
            <div className="notice">
              {gallery.is_running && <span role="status">Starting your app to take pictures of its components…</span>}
              {!gallery.is_running && !gallery.can_run && (
                <span>To see your components drawn, say how your app runs. <button className="action" onClick={() => go({ type: "setup" })}>Set up</button></span>
              )}
              {!gallery.is_running && gallery.can_run && (gallery.pictures || gallery.problem) && (
                <span className="quiet">
                  {gallery.problem ? "The components could not be drawn." : "Pictures are from your last commit."}{" "}
                  <button className="action" onClick={() => void start()}>{gallery.problem ? "Try again" : "Take new ones"}</button>
                </span>
              )}
              {!gallery.is_running && gallery.problem && <details><summary>What went wrong</summary><pre>{gallery.problem}</pre></details>}
            </div>
          )}
          {error && <p role="alert">{error}</p>}
        </div>
        {useful.nodes.length > 0
          ? <MapCanvas graph={useful} drawn={drawn} live={live} selection={selection} onSelect={select} target={target} trail={trail} />
          : <p className="message">No pages, endpoints or tables found. Try the Files view.</p>}
      </section>
      <aside>
        {live.pointed ? (
          <PointPanel key={live.pointed.count} pointed={live.pointed} graph={graph} onSent={onStarted} onClose={live.clearPointed} />
        ) : following ? (
          <TrailPanel key={following} id={following} graph={graph} code={{ type: "repo" }} onTrail={follow} onOpen={goTo} onClose={() => goTo(following)} />
        ) : selection?.type === "node" || selection?.type === "link" ? (
          <Details
            key={JSON.stringify(selection)} selection={selection} graph={graph} code={{ type: "repo" }} onSelect={select} onFollow={setFollowing}
            picture={picture && <>
              <img className="drawn" src={picture.url} alt="What it looks like in the app" />
              <p className="row"><small className="quiet">As on {picture.page}</small>
                {page && <button className="action" onClick={() => { live.controls(page).show(); }}>Open {page.label} live</button>}
              </p>
            </>}
          />
        ) : <>
          <h2>Your app as a map</h2>
          <p>Each row is something your app is about. The columns go from what people see to where the data is.</p>
          <p>Click a box to go inside, or zoom with the mouse wheel. Click a block to see its code and what it is connected to.</p>
          {graph.unresolved.length > 0 && <details>
            <summary>{graph.unresolved.length} requests with no known target</summary>
            <p>The address is only known at runtime, or belongs to an outside service.</p>
            {graph.unresolved.slice(0, 20).map((call) => <Source key={`${call.file}:${call.line}`} title={call.expression} location={call} />)}
          </details>}
        </>}
      </aside>
    </main>
  );
}
