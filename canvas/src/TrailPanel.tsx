import { useEffect, useMemo, useState } from "react";
import { type Code, Proof } from "./Details";
import type { ShownGraph } from "./simplify";
import { blocksOn, type Deed, type End, fitsName, nearTo, trailsOf } from "./trail";

const name = (id: string) => id.slice(id.indexOf(":") + 1);
const kind = (id: string) => id.slice(0, id.indexOf(":"));
const VERB = { renders: "shows", http: "requests", reads: "reads from", writes: "writes to", imports: "uses" };
const DEEDS: Record<Deed, string> = { see: "See something", create: "Create something", change: "Change something", remove: "Delete something", other: "Something else" };
const described = ({ id, does, via }: End) => (does === "requests" || via === "" ? name(id) : `${name(via)}, which ${does === "reads" ? "reads" : "writes to"} ${name(id)}`);

/** The way from a page to the data through one block, with the code of each step. */
export function TrailPanel({ id: chosen, graph, code, onTrail, onOpen, onClose, onAsk }: {
  id: string; graph: ShownGraph; code: Code; onTrail: (blocks: string[]) => void; onOpen: (id: string) => void; onClose: () => void; /** Without it, the way out to Claude is not offered. */ onAsk?: (question: string) => void;
}) {
  const [near, setNear] = useState<string>();
  const id = near ?? chosen;
  const { starts, ends } = useMemo(() => trailsOf(graph, id), [graph, id]);
  const [start, setStart] = useState<string>();
  const [end, setEnd] = useState<string>();
  const from = starts.find((option) => option.key === start) ?? starts[0];
  // A way that does not fit the name is not drawn, unless somebody asks for it.
  const doubtful = near === undefined && !end && ends[0] !== undefined && !fitsName(id, ends[0]);
  const others = useMemo(() => (doubtful ? nearTo(graph, id) : []), [doubtful, graph, id]);
  const to = ends.find((option) => option.key === end) ?? (doubtful ? undefined : ends[0]);
  const trail = useMemo(() => [...(from?.trail ?? []), ...(to?.trail ?? [])], [from, to]);
  const blocks = useMemo(() => blocksOn(trail, id), [trail, id]);
  useEffect(() => onTrail(blocks), [blocks.join("\n")]);
  const languageOf = (id: string) => graph.nodes.find((node) => node.id === id)?.language;
  return (
    <>
      <button className="action" onClick={onClose}>Back to the block</button>
      <h2>Follow the data</h2>
      <p>What happens between the page and the data, one step at a time.</p>
      {near && <p className="quiet">This is {name(near)}, which is on the same screen as {name(chosen)}. <button className="link" onClick={() => { setNear(undefined); setStart(undefined); setEnd(undefined); }}>Back to {name(chosen)}</button></p>}
      {starts.length > 1 && (
        <label className="field">Start on
          <select value={from?.key} onChange={(event) => setStart(event.target.value)}>{starts.map(({ key, id, does }) => <option key={key} value={key}>{name(id)}{does && `, which ${does === "reads" ? "reads it" : "writes to it"}`}</option>)}</select>
        </label>
      )}
      {(ends.length > 1 || doubtful) && (
        <label className="field">What happens
          <select value={to?.key ?? ""} onChange={(event) => setEnd(event.target.value || undefined)}>{doubtful && <option value="">Choose…</option>}{(Object.keys(DEEDS) as Deed[]).map((deed) => {
            const own = ends.filter((end) => end.deed === deed);
            return own.length > 0 && <optgroup key={deed} label={DEEDS[deed]}>{own.map((end) => <option key={end.key} value={end.key}>{described(end)}</option>)}</optgroup>;
          })}</select>
        </label>
      )}
      {doubtful && (
        <div className="panel-offer">
          <p>{name(id)} sends no request that fits its name. {others.length > 0 ? "It probably opens something else on the same screen:" : "It may only open something else, or send a request that the map cannot see."}</p>
          {others.map(({ id, end }) => <button key={id} className="near" onClick={() => { setNear(id); setStart(from?.key); setEnd(end.key); }}><b>{name(id)}</b><small>{name(end.via)}</small></button>)}
          {onAsk && <button className="action" onClick={() => onAsk(`What happens when somebody uses ${name(id)}, from the screen to the database?`)}>Ask Claude, up to $0.50</button>}
        </div>
      )}
      {to && !end && ends.length > 1 && <p className="quiet">{ends.length} ways lead from here to data. This one fits the name best.</p>}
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
