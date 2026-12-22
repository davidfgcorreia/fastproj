import {
  Background, Controls, type Edge, Handle, MarkerType, type Node, type NodeProps, Position, ReactFlow, ReactFlowProvider,
} from "@xyflow/react";
import { useEffect, useMemo, useState } from "react";
import { type Analysis, fetchAnalysis, type GraphNode } from "./api";
import { Details, type Selection } from "./Details";
import { layout, NODE, type Positions } from "./layout";

type BlockNode = Node<{ block: GraphNode }, "block">;

function Block({ data: { block } }: NodeProps<BlockNode>) {
  return (
    <div className="block" data-kind={block.kind} style={NODE}>
      <Handle type="target" position={Position.Left} />
      <small>{block.kind} · {block.language}</small>
      <strong title={block.label}>{block.label}</strong>
      <Handle type="source" position={Position.Right} />
    </div>
  );
}
const nodeTypes = { block: Block };
const VIEWS = { architecture: "Architecture", modules: "Files" } as const;
type View = keyof typeof VIEWS;

export function App() {
  const [analysis, setAnalysis] = useState<Analysis>();
  const [error, setError] = useState<string>();
  const [view, setView] = useState<View>("architecture");
  const [placed, setPlaced] = useState<{ view: View; positions: Positions }>();
  const [selection, setSelection] = useState<Selection>();

  useEffect(() => {
    fetchAnalysis().then(setAnalysis, (reason: Error) => setError(reason.message));
  }, []);
  const graph = analysis?.[view];
  useEffect(() => {
    if (!graph) return;
    let isCurrent = true;
    layout(graph).then(
      (positions) => isCurrent && setPlaced({ view, positions }),
      (reason: Error) => isCurrent && setError(reason.message),
    );
    return () => { isCurrent = false; };
  }, [graph, view]);

  const nodes = useMemo<BlockNode[]>(() => {
    if (!graph || placed?.view !== view) return [];
    return graph.nodes.map((block) => ({
      id: block.id, type: "block", position: placed.positions.get(block.id) ?? { x: 0, y: 0 }, data: { block },
      selected: selection?.type === "node" && selection.node.id === block.id,
    }));
  }, [graph, placed, view, selection]);
  const edges = useMemo<Edge[]>(() => graph?.links.map((link, index) => ({
    id: String(index), source: link.from, target: link.to, label: view === "modules" ? undefined : link.kind,
    className: `${link.kind} ${link.certainty}`, markerEnd: { type: MarkerType.ArrowClosed },
    selected: selection?.type === "link" && selection.link === link,
  })) ?? [], [graph, view, selection]);

  if (error) return <main className="message"><h1>Could not read the repo</h1><pre>{error}</pre></main>;
  if (!analysis || !graph) return <main className="message"><p>Reading the code…</p></main>;
  return (
    <ReactFlowProvider>
      <header>
        <strong>{analysis.repo}</strong>
        <nav>{(Object.keys(VIEWS) as View[]).map((key) => (
          <button key={key} aria-pressed={view === key} onClick={() => { setView(key); setSelection(undefined); }}>{VIEWS[key]}</button>
        ))}</nav>
        <span>{graph.nodes.length} blocks, {graph.links.length} links</span>
      </header>
      <main>
        <section aria-label="Code graph">
          {nodes.length > 0 && (
            <ReactFlow
              key={view} nodes={nodes} edges={edges} nodeTypes={nodeTypes} fitView minZoom={0.05} nodesConnectable={false}
              nodesDraggable={false} onlyRenderVisibleElements
              onNodeClick={(_, node) => setSelection({ type: "node", node: node.data.block })}
              onEdgeClick={(_, edge) => setSelection({ type: "link", link: graph.links[Number(edge.id)]! })}
              onPaneClick={() => setSelection(undefined)}
            >
              <Background gap={24} /><Controls showInteractive={false} />
            </ReactFlow>
          )}
          {graph.nodes.length === 0 && <p className="message">No pages, endpoints or tables found. Try the Files view.</p>}
        </section>
        <Details selection={selection} graph={graph} onSelect={setSelection} />
      </main>
    </ReactFlowProvider>
  );
}
