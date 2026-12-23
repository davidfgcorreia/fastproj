import { useEffect, useMemo, useState } from "react";
import { type Code, Proof } from "./Details";
import type { ShownGraph } from "./simplify";
import { blocksOn, trailsOf } from "./trail";

const name = (id: string) => id.slice(id.indexOf(":") + 1);
const kind = (id: string) => id.slice(0, id.indexOf(":"));
const VERB = { renders: "shows", http: "requests", reads: "reads from", writes: "writes to", imports: "uses" };
const TO = { reads: "Reads", writes: "Writes", requests: "Requests" };

/** The way from a page to the data through one block, with the code of each step. */
export function TrailPanel({ id, graph, code, onTrail, onOpen, onClose }: {
  id: string; graph: ShownGraph; code: Code; onTrail: (blocks: string[]) => void; onOpen: (id: string) => void; onClose: () => void;
}) {
  const { starts, ends } = useMemo(() => trailsOf(graph, id), [graph, id]);
  const [start, setStart] = useState<string>();
  const [end, setEnd] = useState<string>();
  const from = starts.find((option) => option.key === start) ?? starts[0];
  const to = ends.find((option) => option.key === end) ?? ends[0];
  const trail = useMemo(() => [...(from?.trail ?? []), ...(to?.trail ?? [])], [from, to]);
  const blocks = useMemo(() => blocksOn(trail, id), [trail, id]);
  useEffect(() => onTrail(blocks), [blocks.join("\n")]);
  const languageOf = (id: string) => graph.nodes.find((node) => node.id === id)?.language;
  return (
    <>
      <button className="action" onClick={onClose}>Back to the block</button>
      <h2>Follow the data</h2>
      <p>What happens between the page and the data, one step at a time.</p>
      {starts.length > 1 && (
        <label className="field">Start on
          <select value={from?.key} onChange={(event) => setStart(event.target.value)}>{starts.map(({ key, id, does }) => <option key={key} value={key}>{name(id)}{does && `, which ${does === "reads" ? "reads it" : "writes to it"}`}</option>)}</select>
        </label>
      )}
      {ends.length > 1 && (
        <label className="field">Go to
          <select value={to?.key} onChange={(event) => setEnd(event.target.value)}>{ends.map(({ key, id, does }) => <option key={key} value={key}>{TO[does]} {name(id)}</option>)}</select>
        </label>
      )}
      {trail.length === 0 && <p className="quiet">Nothing was found that connects this block to a page or to data.</p>}
      <ol className="trail">{blocks.map((block, index) => {
        const next = trail[index];
        return (
          <li key={block}>
            <p className="kind" data-kind={kind(block)}>{kind(block)}{languageOf(block) && ` · ${languageOf(block)}`}</p>
            <button onClick={() => onOpen(block)}><strong>{name(block)}</strong></button>
            {next?.evidence.map((hop, index) => <Proof key={index} code={code} title={index === 0 ? `${VERB[next.kind]} ${name(next.to)}` : `through ${hop.symbol}`} location={hop} />)}
          </li>
        );
      })}</ol>
    </>
  );
}
