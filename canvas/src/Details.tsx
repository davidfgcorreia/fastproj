import { Icon } from "./Icons";
import type { ReactNode } from "react";
import type { FileDiff, Finding, Location } from "./api";
import { CHANGE_WORDS } from "./change";
import { Diff } from "./Diff";
import type { ShownGraph } from "./simplify";
import type { Notes } from "./notes";
import { BlockPromises } from "./PromiseItem";
import { Reach } from "./Reach";
import { linkId, type Selection } from "./selection";
import { Source } from "./Source";

/** Where the code of a selection comes from. A run has its own copy of the code, so only its diffs can be shown. */
export type Code = { type: "repo" } | { type: "run"; files: FileDiff[]; findings: Finding[]; notes: Notes | undefined };

export function Proof({ code, title, location, end }: { code: Code; title: string; location: Location; end?: number }) {
  if (code.type === "repo") return <Source title={title} location={location} end={end} />;
  return <p className="place"><strong>{title}</strong><span>{location.file}:{location.line}</span></p>;
}

function Diffs({ code, locations }: { code: Code; locations: Location[] }) {
  if (code.type === "repo") return null;
  // In the order of the places, so the code of the block itself comes first.
  const touched = [...new Set(locations.map((location) => location.file))];
  const diffs = touched.flatMap((file) => code.files.filter((diff) => diff.file === file));
  if (diffs.length === 0) return null;
  return <><h3>Changes</h3>{diffs.map((diff) => <Diff key={diff.file} diff={diff} findings={code.findings} notes={code.notes} />)}</>;
}

const VERB = { renders: "shows", http: "requests", reads: "reads from", writes: "writes to", imports: "uses" };
const name = (id: string) => id.slice(id.indexOf(":") + 1);

/** A table can have a long line of migrations. */
const SHOWN_PARTS = 4;

export function Details({ selection, graph, code, picture, onSelect, onFollow }: {
  selection: Extract<Selection, { type: "node" | "link" }>;
  graph: ShownGraph;
  code: Code;
  /** What the block looks like in the app. */
  picture?: ReactNode;
  onSelect: (selection: Selection) => void;
  /** Shows the way from a page to the data through this block. */
  onFollow?: (id: string) => void;
}) {
  if (selection.type === "node") {
    const node = graph.nodes.find((node) => node.id === selection.id);
    if (!node) return <p>This block is not in the graph any more.</p>;
    const links = graph.links.filter((link) => link.from === node.id || link.to === node.id);
    return (
      <>
        <p className="kind" data-kind={node.kind}>{node.kind}{node.change && ` · ${CHANGE_WORDS[node.change]}`}</p>
        <h2>{node.label}</h2>
        {onFollow && node.change !== "removed" && links.length > 0 && <button className="offer" onClick={() => onFollow(node.id)}><Icon name="way" /><span><b>Follow the data</b><small>From the screen to the database, step by step</small></span><Icon name="next" /></button>}
        {picture}
        <Proof code={code} title="Defined here" location={node.location} end={node.end} />
        {node.parts?.slice(0, SHOWN_PARTS).map((part) => <Proof key={`${part.file}:${part.line}`} code={code} title="Includes" location={part} end={part.end} />)}
        {node.parts && node.parts.length > SHOWN_PARTS && <p className="quiet">And {node.parts.length - SHOWN_PARTS} more places.</p>}
        {code.type === "repo" && <BlockPromises key={`promises ${node.id}`} places={[{ ...node.location, end: node.end }, ...(node.parts ?? [])]} />}
        <h3>{links.length === 0 ? "Nothing is connected to this block" : "Connections"}</h3>
        <ul>{links.map((link) => (
          <li key={linkId(link)}>
            <button onClick={() => onSelect({ type: "link", id: linkId(link) })}>
              {name(link.from)} <em>{VERB[link.kind]}</em> {name(link.to)}
              {link.shared && <em> · through {link.shared}</em>}
              {link.change && link.change !== "same" && <em> · {CHANGE_WORDS[link.change]}</em>}
            </button>
          </li>
        ))}</ul>
        {code.type === "repo" && <Reach key={node.id} block={node.id} onOpen={(id) => onSelect({ type: "node", id })} />}
        <Diffs code={code} locations={[node.location, ...(node.parts ?? []), ...links.flatMap((link) => link.evidence)]} />
      </>
    );
  }
  const link = graph.links.find((link) => linkId(link) === selection.id);
  if (!link) return <p>This link is not in the graph any more.</p>;
  return (
    <>
      <p className="kind">
        {link.certainty === "proven" ? "Link" : "Guessed link"}{link.change && ` · ${CHANGE_WORDS[link.change]}`}
      </p>
      <h2>{name(link.from)} <em>{VERB[link.kind]}</em> {name(link.to)}</h2>
      <p className="row left">{[link.from, link.to].map((end) => (
        <button key={end} className="action" onClick={() => onSelect({ type: "node", id: end })}><i className="glyph" data-kind={end.slice(0, end.indexOf(":"))} />Go to {name(end)}</button>
      ))}</p>
      {link.certainty === "guessed" && <p>The target fits, but part of the request or query is only known at runtime.</p>}
      {link.evidence.map((hop, index) => <Proof key={index} code={code} title={hop.symbol} location={hop} />)}
      <Diffs code={code} locations={link.evidence} />
    </>
  );
}
