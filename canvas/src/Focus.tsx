import { type ReactNode, useMemo, useState } from "react";
import { around } from "./simplify";
import type { ShownGraph } from "./GraphCanvas";

/** More blocks than this cannot be read at once. */
const LIMIT = 80;
/** The path of one block keeps the nearest ones. */
const PATH_LIMIT = 40;
const RESULTS = 12;

/**
 * Shows a large graph in parts: the path of one block through the app, or what is around `seeds`.
 * A small graph is shown whole.
 */
export function useFocus<G extends ShownGraph>(graph: G, seeds: string[]) {
  const [focus, setFocus] = useState<{ id: string } | "all">();
  const isLarge = graph.nodes.length > LIMIT;
  const id = typeof focus === "object" ? focus.id : undefined;
  const key = seeds.join("\n");
  const shown = useMemo(() => {
    if (id === undefined && (!isLarge || focus === "all")) return graph;
    const starts = key ? key.split("\n") : [];
    return around(graph, id === undefined ? starts : [id, ...starts], id === undefined ? LIMIT : PATH_LIMIT);
  }, [graph, id, focus, isLarge, key]);
  return { shown, isLarge, id, focus: (id: string) => setFocus({ id }), showAll: () => setFocus("all"), reset: () => setFocus(undefined) };
}

/** A search box for blocks. */
export function Find({ graph, onChoose, children }: { graph: ShownGraph; onChoose: (id: string) => void; children?: ReactNode }) {
  const [text, setText] = useState("");
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const found = useMemo(() => {
    if (words.length === 0) return [];
    const matches = graph.nodes.filter((node) => words.every((word) => node.id.toLowerCase().includes(word)));
    return matches.sort((a, b) => a.label.length - b.label.length);
  }, [graph, words.join(" ")]);

  function choose(id: string) {
    setText("");
    onChoose(id);
  }

  return (
    <div className="find" role="search">
      <input
        type="search" aria-label="Find a block" placeholder="Find a page, endpoint, table…" value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => { if (event.key === "Enter" && found[0]) { event.preventDefault(); choose(found[0].id); } }}
      />
      {children}
      {words.length > 0 && (
        <ul>
          {found.slice(0, RESULTS).map((node) => (
            <li key={node.id}><button onClick={() => choose(node.id)}><small data-kind={node.kind}>{node.kind}</small> {node.label}</button></li>
          ))}
          {found.length === 0 && <li className="quiet">Nothing matches.</li>}
          {found.length > RESULTS && <li className="quiet">And {found.length - RESULTS} more. Type more to narrow it down.</li>}
        </ul>
      )}
    </div>
  );
}

export function FocusBar({ graph, view, onFocus }: {
  graph: ShownGraph;
  view: ReturnType<typeof useFocus>;
  onFocus?: (id: string) => void;
}) {
  const total = graph.nodes.length;
  const count = view.shown.nodes.length;
  const label = graph.nodes.find((node) => node.id === view.id)?.label;
  return (
    <Find graph={graph} onChoose={(id) => { view.focus(id); onFocus?.(id); }}>
      {(view.isLarge || label) && (
        <span className="quiet">
          {label ? `Around ${label}: ` : ""}{count} of {total} blocks{" "}
          {count < total && <button className="action" onClick={view.showAll}>Show all</button>}{" "}
          {(label || (view.isLarge && count === total)) && <button className="action" onClick={view.reset}>Reset</button>}
        </span>
      )}
    </Find>
  );
}

/** What stands in the empty canvas of a large repo until a block is chosen. */
export function Start({ graph, onFocus }: { graph: ShownGraph; onFocus: (id: string) => void }) {
  const groups = (["page", "endpoint", "table", "module"] as const).map((kind) => {
    const nodes = graph.nodes.filter((node) => node.kind === kind);
    const degree = new Map<string, number>();
    for (const { from, to } of graph.links) for (const id of [from, to]) degree.set(id, (degree.get(id) ?? 0) + 1);
    return { kind, count: nodes.length, busiest: nodes.sort((a, b) => (degree.get(b.id) ?? 0) - (degree.get(a.id) ?? 0)).slice(0, 10) };
  }).filter(({ count }) => count > 0);
  return (
    <div className="start">
      <h1>{graph.nodes.length} blocks are too many to read at once</h1>
      <p>Find a block to see its path through the app, or start with one that has many links.</p>
      <div>{groups.map(({ kind, count, busiest }) => (
        <section key={kind}>
          <h2>{count} {kind === "module" ? "files" : count === 1 ? kind : `${kind}s`}</h2>
          <ul>{busiest.map((node) => <li key={node.id}><button onClick={() => onFocus(node.id)}>{node.label}</button></li>)}</ul>
        </section>
      ))}</div>
    </div>
  );
}
