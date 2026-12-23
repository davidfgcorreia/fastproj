import { useEffect, useMemo, useState } from "react";
import type { Graph, NodeKind } from "./api";
import { Proof } from "./Details";
import type { Drawn } from "./gallery";
import { learn } from "./learned";
import { go } from "./route";
import { blocksOn, exampleOf } from "./trail";

const name = (id: string) => id.slice(id.indexOf(":") + 1);
const TOLD: Record<NodeKind, (name: string) => { title: string; text: string }> = {
  page: (name) => ({ title: `Somebody opens ${name}`, text: "Pages are blue. A page is an address in your app, and what people see there." }),
  component: (name) => ({ title: `${name} draws a part of it`, text: "Components are teal. They are the pieces a page is made of, and they often ask for the data." }),
  endpoint: (name) => ({ title: `The server answers at ${name}`, text: "Endpoints are violet. This code runs on the server, checks who asks, and gets what is needed." }),
  table: (name) => ({ title: `The data is in ${name}`, text: "Tables are magenta. This is where it is kept when everybody has closed the app." }),
  module: (name) => ({ title: name, text: "A file of your project." }),
};

/** Explains the map with one page of the user's own app. Made from the graph alone, so it costs nothing. */
export function ExamplePanel({ graph, drawn, onStep, onEnd }: { graph: Graph; drawn: ReadonlyMap<string, Drawn>; /** The whole way, and the part of it to look at now. */ onStep: (blocks: string[], now: string[]) => void; onEnd: () => void }) {
  const [place, setPlace] = useState(0);
  // Pictures arrive later. The example may change for them as long as nobody has begun to read it.
  const [liked, setLiked] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { if (place === 0 && liked.size === 0 && drawn.size > 0) setLiked(new Set(drawn.keys())); }, [drawn]);
  const trail = useMemo(() => exampleOf(graph, (page) => liked.has(page)), [graph, liked]);
  const blocks = useMemo(() => (trail ? blocksOn(trail, "") : []), [trail]);
  const isOver = place >= blocks.length;
  const id = blocks[Math.min(place, blocks.length - 1)];
  useEffect(() => { if (id) onStep(blocks, isOver ? blocks : blocks.slice(Math.max(0, Math.min(place, blocks.length - 2)), place + 2)); }, [id, place]);
  useEffect(() => { if (isOver && trail) learn("example"); }, [isOver, trail]);
  useEffect(() => {
    const step = (event: KeyboardEvent) => {
      if (event.key === "ArrowRight") setPlace((place) => Math.min(place + 1, blocks.length));
      if (event.key === "ArrowLeft") setPlace((place) => Math.max(place - 1, 0));
    };
    window.addEventListener("keydown", step);
    return () => window.removeEventListener("keydown", step);
  }, [blocks.length]);
  if (!trail || !id) return <><h2>No example here</h2><p>The map found no page that leads to an endpoint or a table. You can still ask a question about the code.</p><button className="action primary" onClick={() => go({ type: "repo", view: "architecture", ask: "" })}>Ask a question</button></>;
  const node = graph.nodes.find((node) => node.id === id);
  const told = node && TOLD[node.kind](node.label);
  const link = trail[place];
  const picture = drawn.get(id);
  return (
    <>
      <p className="row"><small className="quiet">{isOver ? "Done" : `Step ${place + 1} of ${blocks.length}`}</small><button className="link" onClick={onEnd}>Close</button></p>
      <div className="steps" aria-hidden="true">{[...blocks, "end"].map((_, index) => <i key={index} data-done={index <= place} />)}</div>
      {isOver ? <>
        <h2>That was the whole way</h2>
        <p>Every box on the map can be read like this. Click one, then choose Follow the data.</p>
        <p className="row left"><button className="action primary" onClick={() => go({ type: "repo", view: "architecture", ask: "" })}>Ask your own question</button><button className="action" onClick={onEnd}>Look around</button></p>
      </> : told && <>
        <p className="kind" data-kind={node.kind}>{node.kind}</p>
        <h2>{told.title}</h2>
        <p>{told.text}</p>
        <p className="row left">
          <button className="action" disabled={place === 0} onClick={() => setPlace(place - 1)}>Back</button>
          <button className="action primary" onClick={() => setPlace(place + 1)}>{link ? "Next" : "Finish"}</button>
        </p>
        {picture && <img className="drawn" src={picture.url} alt="What it looks like in the app" />}
        {link?.evidence[0] && <><h3>The line that leads on to {name(link.to)}</h3><Proof code={{ type: "repo" }} title={name(link.from)} location={link.evidence[0]} /></>}
        {!link && <><h3>Where it is defined</h3><Proof code={{ type: "repo" }} title={node.label} location={node.location} end={node.end} /></>}
      </>}
    </>
  );
}
