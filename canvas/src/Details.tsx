import { useEffect, useState } from "react";
import { type Excerpt, fetchExcerpt, type Graph, type GraphLink, type GraphNode, type Location } from "./api";

export type Selection = { type: "node"; node: GraphNode } | { type: "link"; link: GraphLink };

function Source({ title, location }: { title: string; location: Location }) {
  const [excerpt, setExcerpt] = useState<Excerpt>();
  const [error, setError] = useState<string>();
  const { file, line } = location;
  useEffect(() => {
    let isCurrent = true;
    fetchExcerpt({ file, line }).then(
      (value) => isCurrent && setExcerpt(value),
      (reason: Error) => isCurrent && setError(reason.message),
    );
    return () => { isCurrent = false; };
  }, [file, line]);
  return (
    <figure className="source">
      <figcaption><strong>{title}</strong><span>{file}:{line}</span></figcaption>
      {error && <p role="alert">{error}</p>}
      <pre>
        {excerpt?.lines.map((text, index) => {
          const number = excerpt.start + index;
          return <code key={number} className={number === line ? "proof" : undefined}><i>{number}</i>{text}{"\n"}</code>;
        })}
      </pre>
    </figure>
  );
}

const VERB = { renders: "shows", http: "requests", reads: "reads from", writes: "writes to", imports: "uses" };
const name = (id: string) => id.slice(id.indexOf(":") + 1);

export function Details({ selection, graph, onSelect }: {
  selection: Selection | undefined; graph: Graph; onSelect: (selection: Selection) => void;
}) {
  if (!selection) {
    return (
      <aside>
        <h2>Select a block or a link</h2>
        <p>Every link opens the lines of code that prove it.</p>
        {graph.unresolved.length > 0 && <>
          <h3>Requests with no known target</h3>
          <p>The address is only known at runtime, or belongs to an outside service.</p>
          {graph.unresolved.map((call) => <Source key={`${call.file}:${call.line}`} title={call.expression} location={call} />)}
        </>}
      </aside>
    );
  }
  if (selection.type === "node") {
    const { node } = selection;
    const links = graph.links.filter((link) => link.from === node.id || link.to === node.id);
    return (
      <aside>
        <p className="kind" data-kind={node.kind}>{node.kind}</p>
        <h2>{node.label}</h2>
        <Source title="Defined here" location={node.location} />
        <h3>{links.length === 0 ? "Nothing links to this block" : "Links"}</h3>
        <ul>{links.map((link) => (
          <li key={`${link.from} ${link.kind} ${link.to}`}>
            <button onClick={() => onSelect({ type: "link", link })}>{name(link.from)} <em>{VERB[link.kind]}</em> {name(link.to)}</button>
          </li>
        ))}</ul>
      </aside>
    );
  }
  const { link } = selection;
  return (
    <aside>
      <p className="kind">{link.certainty === "proven" ? "Link" : "Guessed link"}</p>
      <h2>{name(link.from)} <em>{VERB[link.kind]}</em> {name(link.to)}</h2>
      {link.certainty === "guessed" && <p>The path matches, but the host is only known at runtime.</p>}
      {link.evidence.map((hop, index) => <Source key={index} title={hop.symbol} location={hop} />)}
    </aside>
  );
}
