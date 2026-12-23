import { useMemo, useState } from "react";
import { Icon } from "./Icons";
import type { ShownGraph } from "./simplify";

const RESULTS = 12;

/** A search box for blocks. */
export function Find({ graph, what = "page, endpoint, table", onChoose }: { graph: ShownGraph; what?: string; onChoose: (id: string) => void }) {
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
      <Icon name="search" />
      <input
        type="search" aria-label="Find a block" placeholder={`Find a ${what}…`} value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => { if (event.key === "Enter" && found[0]) { event.preventDefault(); choose(found[0].id); } }}
      />
      {words.length > 0 && (
        <ul>
          {found.slice(0, RESULTS).map((node) => (
            <li key={node.id}><button onClick={() => choose(node.id)}>{node.kind !== "module" && <><small data-kind={node.kind}>{node.kind}</small> </>}{node.label}</button></li>
          ))}
          {found.length === 0 && <li className="quiet">Nothing matches.</li>}
          {found.length > RESULTS && <li className="quiet">And {found.length - RESULTS} more. Type more to narrow it down.</li>}
        </ul>
      )}
    </div>
  );
}
