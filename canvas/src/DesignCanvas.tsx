import {
  Background, ConnectionMode, Controls, type Edge, MarkerType, type OnNodesChange, ReactFlow, ReactFlowProvider, useReactFlow,
} from "@xyflow/react";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import type { Graph, GraphNode } from "./api";
import { Block, type BlockNode } from "./Block";
import { connect, type Draft, type DrawnKind, KINDS, place } from "./draft";
import { type Box, layout, NODE } from "./layout";
import { linkId, type Selection } from "./selection";

const nodeTypes = { block: Block };
/** The buttons float over the top of the canvas. */
const ROOM = { top: "130px", right: "40px", bottom: "40px", left: "40px" } as const;

type Props = {
  search: ReactNode;
  graph: Graph;
  draft: Draft;
  onDraft: (change: (draft: Draft) => Draft) => void;
  selection: Selection | undefined;
  onSelect: (selection: Selection | undefined) => void;
};

function Canvas({ search, graph, draft, onDraft, selection, onSelect }: Props) {
  const [boxes, setBoxes] = useState<Map<string, Box>>();
  const [error, setError] = useState<string>();
  const { screenToFlowPosition, setCenter, getZoom, fitView } = useReactFlow();

  // Only what exists is laid out. Drawn blocks stay where the user puts them.
  useEffect(() => {
    let isCurrent = true;
    layout(graph.nodes.map((node) => ({ id: node.id, ...NODE })), graph.links).then(
      (boxes) => isCurrent && setBoxes(boxes),
      (reason: Error) => isCurrent && setError(reason.message),
    );
    return () => { isCurrent = false; };
  }, [graph]);

  const isWaiting = draft.blocks.some((block) => block.needsPlace);
  useEffect(() => {
    if (!boxes || !isWaiting) return;
    const drawn = draft.blocks.filter((block) => block.isNew).map((block) => ({ id: block.key }));
    const linked = draft.links.flatMap(({ from, to }) => [{ id: from }, { id: to }]);
    onDraft((draft) => place(draft, graph, boxes));
    const timer = setTimeout(() => void fitView({ nodes: [...drawn, ...linked], padding: ROOM, maxZoom: 1, duration: 400 }), 100);
    return () => clearTimeout(timer);
    // Only new blocks start this. Placing them ends it.
  }, [boxes, isWaiting]);

  const nodes = useMemo<BlockNode[]>(() => {
    if (!boxes) return [];
    const edited = new Set(draft.blocks.filter((block) => !block.isNew).map((block) => block.key));
    const existing = graph.nodes.map((block): BlockNode => {
      const { x, y } = boxes.get(block.id) ?? { x: 0, y: 0 };
      const change = edited.has(block.id) ? "changed" as const : undefined;
      return { id: block.id, type: "block", position: { x, y }, ...NODE, data: { block, change, isDrawing: true } };
    });
    const drawn = draft.blocks.filter((block) => block.isNew).map(({ key, kind, label, x, y }): BlockNode => {
      const block: GraphNode = { id: key, kind, label: label || `New ${kind}`, language: "new", location: { file: "", line: 0 }, end: 0 };
      return { id: key, type: "block", position: { x, y }, ...NODE, draggable: true, data: { block, change: "added", isDrawing: true } };
    });
    return [...existing, ...drawn].map((node) => ({ ...node, selected: selection?.type === "node" && selection.id === node.id }));
  }, [boxes, graph, draft.blocks, selection]);

  const edges = useMemo<Edge[]>(() => {
    const isSelected = (id: string) => selection?.type === "link" && selection.id === id;
    const existing = graph.links.map((link) => ({
      id: linkId(link), source: link.from, target: link.to, label: link.kind, className: `same ${link.certainty}`,
      markerEnd: { type: MarkerType.ArrowClosed }, selected: isSelected(linkId(link)),
    }));
    const drawn = draft.links.map((link) => ({
      id: linkId(link), source: link.from, target: link.to, label: `${link.kind} · new`, className: "added",
      markerEnd: { type: MarkerType.ArrowClosed, color: "var(--added)" }, selected: isSelected(linkId(link)),
    }));
    return [...existing, ...drawn];
  }, [graph, draft.links, selection]);

  function add(kind: DrawnKind) {
    const canvas = document.querySelector(".react-flow")?.getBoundingClientRect();
    if (!canvas) return;
    const center = screenToFlowPosition({ x: canvas.x + canvas.width / 2, y: canvas.y + canvas.height / 2 });
    const taken = [...nodes.map((node) => node.position)];
    const position = { x: center.x - NODE.width / 2, y: center.y - NODE.height / 2 };
    const isTaken = () => taken.some(({ x, y }) => Math.abs(x - position.x) < NODE.width && Math.abs(y - position.y) < NODE.height);
    while (isTaken()) position.y += NODE.height + 20;
    const key = `new-${crypto.randomUUID()}`;
    const texts = { label: "", purpose: "", inputs: "", outputs: "", rules: "", acceptance: "" };
    onDraft((draft) => ({ ...draft, blocks: [...draft.blocks, { key, isNew: true, kind, ...texts, ...position }] }));
    onSelect({ type: "node", id: key });
    void setCenter(position.x + NODE.width / 2, position.y + NODE.height / 2, { zoom: Math.max(getZoom(), 0.7), duration: 200 });
  }

  const move: OnNodesChange<BlockNode> = (changes) => {
    const moved = new Map<string, { x: number; y: number }>();
    for (const change of changes) if (change.type === "position" && change.position) moved.set(change.id, change.position);
    if (moved.size === 0) return;
    onDraft((draft) => ({ ...draft, blocks: draft.blocks.map((block) => ({ ...block, ...moved.get(block.key) })) }));
  };

  if (error) return <pre className="message" role="alert">{error}</pre>;
  return (
    <>
      <div className="float" role="toolbar" aria-label="Add a block">
        Add {KINDS.map((kind) => <button key={kind} className="action" data-kind={kind} onClick={() => add(kind)}>{kind}</button>)}
        <span className="quiet">Drag from the side of a block to connect it</span>
        {search}
      </div>
      {boxes && (
        <ReactFlow
          nodes={nodes} edges={edges} nodeTypes={nodeTypes} fitView fitViewOptions={{ padding: ROOM }} minZoom={0.05} nodesDraggable={false} deleteKeyCode={null}
          connectionMode={ConnectionMode.Loose} connectionRadius={40}
          onNodesChange={move}
          onConnect={({ source, target }) => onDraft((draft) => connect(draft, graph, source, target))}
          onNodeClick={(_, node) => onSelect({ type: "node", id: node.id })}
          onEdgeClick={(_, edge) => onSelect({ type: "link", id: edge.id })}
          onPaneClick={() => onSelect(undefined)}
        >
          <Background gap={24} /><Controls showInteractive={false} />
        </ReactFlow>
      )}
    </>
  );
}

export const DesignCanvas = (props: Props) => <ReactFlowProvider><Canvas {...props} /></ReactFlowProvider>;
