import { useEffect, useMemo, useState } from "react";
import { type Graph, type Run, startRepoPreview } from "./api";
import { AskPanel } from "./AskPanel";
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
import { ExamplePanel } from "./ExamplePanel";
import { Icon } from "./Icons";
import { useBack } from "./useBack";
import { TourPanel } from "./TourPanel";
import { TrailPanel } from "./TrailPanel";

export function ArchitectureView({ graph, block, isTour, isExample, ask, onStarted }: { graph: Graph; /** Where to go first. */ block: string | undefined; isTour: boolean; isExample: boolean; ask: string | undefined; onStarted: (run: Run) => void }) {
  const [selection, setSelection] = useState<Selection>();
  const [target, setTarget] = useState<{ ids: string[]; count: number } | undefined>(block ? { ids: [block], count: 1 } : undefined);
  const [following, setFollowing] = useState<string>();
  const [trail, setTrail] = useState<string[]>();
  const follow = (blocks: string[]) => {
    setTrail(blocks);
    setTarget((old) => ({ ids: blocks, count: (old?.count ?? 0) + 1 }));
  };
  const select = (selection: Selection | undefined) => { setFollowing(undefined); setTrail(undefined); setSelection(selection); };
  const { graph: useful, notice } = useSimplified(graph, trail ?? (block ? [block] : undefined));
  const { drawn, gallery, error, start } = useGallery();
  const live = useLivePages(startRepoPreview, true, true);
  const goTo = (id: string) => {
    select({ type: "node", id });
    setTarget((old) => ({ ids: [id], count: (old?.count ?? 0) + 1 }));
  };
  useEffect(() => { if (block) goTo(block); }, [block]);
  const showAll = () => {
    select(undefined);
    if (isTour || isExample || ask !== undefined) go({ type: "repo", view: "architecture" });
    setTarget((old) => ({ ids: useful.nodes.map(({ id }) => id), count: (old?.count ?? 0) + 1 }));
  };
  useBack(showAll);
  const picture = selection?.type === "node" ? drawn.get(selection.id) : undefined;
  const page = useMemo(() => graph.nodes.find((node) => node.kind === "page" && drawn.get(node.id)?.page === picture?.page), [graph, drawn, picture]);
  const hasPages = graph.nodes.some((node) => node.kind === "page");
  return (
    <main>
      <section className="framed" aria-label="Map of the app">
        <div className="bar">
          <ModeSwitch mode="view" />
          <Find graph={useful} onChoose={goTo} />
          <button className="action" title="Show all of it again (Esc)" onClick={showAll}>Whole project</button>
          <button className="action asks-claude" onClick={() => { select(undefined); go({ type: "repo", view: "architecture", ask: "" }); }}><Icon name="chat" />Ask</button>
          {notice}
          {error && <p role="alert">{error}</p>}
        </div>
        {useful.nodes.length > 0
          ? <MapCanvas name="architecture" graph={useful} drawn={drawn} live={live} isStill={gallery?.can_run === false} selection={selection} onSelect={select} target={target} trail={trail} />
          : <p className="message">No pages, endpoints or tables found. Try the Files view.</p>}
      </section>
      <aside>
        {live.pointed ? (
          <PointPanel key={live.pointed.count} pointed={live.pointed} graph={graph} onSent={onStarted} onClose={live.clearPointed} />
        ) : following ? (
          <TrailPanel key={following} id={following} graph={graph} code={{ type: "repo" }} onTrail={follow} onOpen={goTo} onClose={() => goTo(following)} onAsk={(ask) => { select(undefined); go({ type: "repo", view: "architecture", ask }); }} />
        ) : isExample && !selection ? (
          <ExamplePanel graph={graph} drawn={drawn} onStep={(blocks, now) => { setTrail(blocks); setTarget((old) => ({ ids: now, count: (old?.count ?? 0) + 1 })); }} onEnd={showAll} />
        ) : isTour && !selection ? (
          <TourPanel onStop={follow} onOpen={goTo} onEnd={() => { select(undefined); go({ type: "repo", view: "architecture" }); }} />
        ) : ask !== undefined && !selection ? (
          <AskPanel text={ask} onAnswer={follow} onOpen={goTo} onEnd={() => { select(undefined); go({ type: "repo", view: "architecture" }); }} />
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
          <p>Each row is something your app is about. From left to right it goes from what people see to where the data is.</p>
          <ul className="hints">
            <li><b>Point</b> at a box to see what it works with</li>
            <li><b>Click</b> a box to go inside, and a block to read its code</li>
            <li><b>Scroll</b> to zoom, drag to move</li>
          </ul>
          {graph.nodes.length > 0 && <div className="offers">
            <button className="offer" onClick={() => go({ type: "repo", view: "architecture", isExample: true })}><Icon name="way" /><span><b>Show me an example</b><small>One page, from the screen to the database. Free.</small></span><Icon name="next" /></button>
            <button className="offer" onClick={() => go({ type: "repo", view: "architecture", ask: "" })}><Icon name="chat" /><span><b>Ask a question</b><small>Claude answers on the map, for up to $0.50</small></span><Icon name="next" /></button>
            <button className="offer" onClick={() => go({ type: "repo", view: "architecture", isTour: true })}><Icon name="map" /><span><b>Take a tour</b><small>The important parts of the code. Costs up to $1.50, once.</small></span><Icon name="next" /></button>
          </div>}
          {hasPages && gallery && (gallery.is_running || !gallery.can_run || gallery.pictures || gallery.problem) && (
            <div className="notice">
              {gallery.is_running && <span role="status">Starting your app to take pictures of its components…</span>}
              {!gallery.is_running && !gallery.can_run && (
                <span>fastproj can show each component as it looks in your app. It needs to know how your app starts. <button className="action" onClick={() => go({ type: "setup" })}>Set up</button></span>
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
