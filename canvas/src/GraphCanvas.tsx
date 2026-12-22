import { Background, Controls, type Edge, MarkerType, ReactFlow, ReactFlowProvider, useReactFlow } from "@xyflow/react";
import { useEffect, useMemo, useState } from "react";
import type { Change, Finding, GraphLink, GraphNode } from "./api";
import { Block, type BlockNode } from "./Block";
import { CHANGE_WORDS } from "./change";
import { type Box, layout, NODE } from "./layout";
import { liveSize, type useLivePages } from "./live";
import type { Presence } from "./presence";
import { linkId, type Selection } from "./selection";

export type ShownGraph = {
  nodes: (GraphNode & { change?: Change })[];
  links: (GraphLink & { change?: Change })[];
};

const nodeTypes = { block: Block };
/** The search box floats over the top of the canvas. */
const ROOM = { top: "110px", right: "30px", bottom: "30px", left: "60px" } as const;
const MARKS: Partial<Record<Change, string>> = { added: "var(--added)", "to-add": "var(--added)", removed: "var(--removed)" };

/** Brings a block that has just grown fully into view. */
function Reveal({ id, box }: { id: string; box: Box }) {
  const { fitView } = useReactFlow();
  const { x, y, width, height } = box;
  useEffect(() => {
    void fitView({ nodes: [{ id }], maxZoom: 1, padding: 0.05, duration: 300 });
  }, [id, x, y, width, height, fitView]);
  return null;
}

export function GraphCanvas({ graph, showKinds, selection, onSelect, live, findings = [], presence }: {
  graph: ShownGraph;
  showKinds: boolean;
  selection: Selection | undefined;
  onSelect: (selection: Selection | undefined) => void;
  live?: ReturnType<typeof useLivePages>;
  findings?: Finding[];
  presence?: Map<string, Presence>;
}) {
  const [placed, setPlaced] = useState<{ graph: ShownGraph; boxes: Map<string, Box> }>();
  const [error, setError] = useState<string>();
  const pages = live?.pages;
  const hasLive = live !== undefined;

  useEffect(() => {
    let isCurrent = true;
    const sized = graph.nodes.map((node) => ({
      id: node.id,
      ...(hasLive && node.kind === "page" && node.change !== "removed" ? liveSize(pages?.get(node.id)) : NODE),
    }));
    layout(sized, graph.links).then(
      (boxes) => isCurrent && setPlaced({ graph, boxes }),
      (reason: Error) => isCurrent && setError(reason.message),
    );
    return () => { isCurrent = false; };
  }, [graph, pages, hasLive]);

  const remarksOn = ({ location, end, parts = [] }: GraphNode) => findings.filter(({ file, line }) => (
    [{ ...location, end }, ...parts].some((part) => file === part.file && line >= part.line && line <= part.end)
  )).length;
  const boxes = placed?.graph === graph ? placed.boxes : undefined;
  const nodes: BlockNode[] = boxes ? graph.nodes.map((block) => {
    const box = boxes.get(block.id) ?? { x: 0, y: 0, ...NODE };
    const isLivePage = block.kind === "page" && block.change !== "removed";
    return {
      id: block.id, type: "block", position: { x: box.x, y: box.y }, width: box.width, height: box.height,
      data: { block, change: block.change, remarks: remarksOn(block), presence: presence?.get(block.id), controls: isLivePage ? live?.controls(block) : undefined },
      selected: selection?.type === "node" && selection.id === block.id,
    };
  }) : [];
  const edges = useMemo<Edge[]>(() => graph.links.map((link) => {
    const word = link.change && link.change !== "same" ? CHANGE_WORDS[link.change] : undefined;
    const color = link.change && MARKS[link.change];
    return {
      id: linkId(link), source: link.from, target: link.to,
      label: [showKinds ? link.kind : undefined, word].filter(Boolean).join(" · ") || undefined,
      className: `${link.certainty} ${link.change ?? ""}`,
      markerEnd: { type: MarkerType.ArrowClosed, ...(color && { color }) },
      selected: selection?.type === "link" && selection.id === linkId(link),
    };
  }), [graph, showKinds, selection]);

  if (error) return <pre className="message" role="alert">{error}</pre>;
  if (nodes.length === 0) return null;
  const latest = live?.latest;
  const revealed = latest === undefined ? undefined : boxes?.get(latest);
  return (
    <ReactFlowProvider>
      <ReactFlow
        nodes={nodes} edges={edges} nodeTypes={nodeTypes} fitView fitViewOptions={{ padding: ROOM }} minZoom={0.05} nodesConnectable={false}
        nodesDraggable={false}
        // A block that is out of view must keep its live page loaded.
        onlyRenderVisibleElements={!live?.pages.size}
        onNodeClick={(_, node) => onSelect({ type: "node", id: node.id })}
        onEdgeClick={(_, edge) => onSelect({ type: "link", id: edge.id })}
        onPaneClick={() => onSelect(undefined)}
      >
        <Background gap={24} /><Controls showInteractive={false} />
        {latest !== undefined && revealed && <Reveal id={latest} box={revealed} />}
      </ReactFlow>
    </ReactFlowProvider>
  );
}
