import { Background, Controls, type Edge, Handle, MarkerType, type Node, type NodeProps, Position, ReactFlow, ReactFlowProvider, useReactFlow } from "@xyflow/react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { GraphNode } from "./api";
import { Block, type BlockNode } from "./Block";
import { type Column, COLUMN_NAMES } from "./flows";
import type { Drawn } from "./gallery";
import type { ShownGraph } from "./GraphCanvas";
import { NODE, type Size } from "./layout";
import { liveSize, type useLivePages } from "./live";
import { bundle, type Matrix, matrix } from "./matrix";
import { linkId, type Selection } from "./selection";

/** Below this the text of a block cannot be read, so its box only shows a name. */
const FAR = 0.45;
const ROOM = "20px";
/** With more links than this, the ones between boxes only show for the chosen block. */
const MANY_LINKS = 250;
const WIDEST = 300;
const TALLEST = 190;

type LaneNode = Node<{ flow: string; count: number }, "lane">;
type ColumnNode = Node<{ column: Column }, "column">;
type CellNode = Node<{ flow: string; column: Column; count: number; isFar: boolean }, "cell">;

const Lane = ({ data: { flow, count } }: NodeProps<LaneNode>) => (
  <div className="lane"><div><strong>{flow}</strong><span>{count} {count === 1 ? "block" : "blocks"}</span></div></div>
);
const ColumnHead = ({ data: { column } }: NodeProps<ColumnNode>) => (
  <div className="column" data-kind={column}><strong>{COLUMN_NAMES[column]}</strong></div>
);
const Cell = ({ data: { flow, column, count, isFar } }: NodeProps<CellNode>) => (
  <div className="cell" data-kind={column} data-far={isFar}>
    <Handle type="target" position={Position.Left} />
    <strong>{flow}</strong><span>{COLUMN_NAMES[column]} · {count}</span>
    <Handle type="source" position={Position.Right} />
  </div>
);
const nodeTypes = { block: Block, lane: Lane, column: ColumnHead, cell: Cell };

/** How large a block is with its picture in it. Small pictures keep their size. */
function sizeOf(picture: Drawn | undefined): Size {
  if (!picture) return NODE;
  const scale = Math.min(1, WIDEST / picture.width, TALLEST / picture.height);
  return { width: Math.max(NODE.width, picture.width * scale + 30), height: NODE.height + 8 + Math.max(24, picture.height * scale) };
}

type Props = {
  graph: ShownGraph;
  drawn: ReadonlyMap<string, Drawn>;
  live: ReturnType<typeof useLivePages>;
  selection: Selection | undefined;
  onSelect: (selection: Selection | undefined) => void;
  /** A block to go to. `count` makes the same one new again. */
  target: { id: string; count: number } | undefined;
};

function Canvas({ graph, drawn, live, selection, onSelect, target }: Props) {
  const [placed, setPlaced] = useState<{ graph: ShownGraph; map: Matrix }>();
  const [error, setError] = useState<string>();
  const { fitView, fitBounds } = useReactFlow();
  const [isFar, setIsFar] = useState(true);
  const frame = useRef<HTMLDivElement>(null);
  const zoom = (value: number) => {
    frame.current?.style.setProperty("--zoom", String(value));
    setIsFar(value < FAR);
  };
  const { pages, latest } = live;

  useEffect(() => {
    let isCurrent = true;
    const size = (node: GraphNode): Size => {
      const own = sizeOf(drawn.get(node.id));
      if (node.kind !== "page") return own;
      const page = pages.get(node.id);
      return page ? liveSize(page) : { width: own.width, height: own.height + 38 };
    };
    matrix(graph, size).then((map) => isCurrent && setPlaced({ graph, map }), (reason: Error) => isCurrent && setError(reason.message));
    return () => { isCurrent = false; };
  }, [graph, drawn, pages]);

  const map = placed?.graph === graph ? placed.map : undefined;
  const chosen = selection?.type === "node" ? selection.id : undefined;
  const near = useMemo(() => {
    if (!chosen) return undefined;
    const links = graph.links.filter((link) => link.from === chosen || link.to === chosen);
    return new Set([chosen, ...links.flatMap((link) => [link.from, link.to])]);
  }, [graph, chosen]);

  const nodes = useMemo<Node[]>(() => {
    if (!map) return [];
    const at = ({ x, y, width, height }: { x: number; y: number; width: number; height: number }) => ({ position: { x, y }, width, height });
    return [
      ...map.rows.map((row): LaneNode => ({ id: row.id, type: "lane", ...at(row), selectable: false, focusable: false, zIndex: -3, data: row })),
      ...map.columns.map((column): ColumnNode => ({ id: column.id, type: "column", ...at(column), selectable: false, focusable: false, data: column })),
      ...map.cells.map((cell): CellNode => ({ id: cell.id, type: "cell", ...at(cell), zIndex: -1, selectable: false, ariaLabel: `${cell.flow}, ${COLUMN_NAMES[cell.column]}`, data: { ...cell, isFar } })),
      // An open live page would load again if it left the canvas.
      ...graph.nodes.filter((block) => map.blocks.has(block.id) && (!isFar || pages.has(block.id))).map((block): BlockNode => ({
        id: block.id, type: "block", ...at(map.blocks.get(block.id) ?? { x: 0, y: 0, ...NODE }),
        className: near && !near.has(block.id) ? "aside" : undefined, hidden: false, selected: block.id === chosen, style: isFar ? { visibility: "hidden" } : undefined,
        data: { block, picture: drawn.get(block.id)?.url, controls: block.kind === "page" ? live.controls(block) : undefined },
      })),
    ];
  }, [map, graph, isFar, drawn, pages, chosen, near]);

  const edges = useMemo<Edge[]>(() => {
    if (!map) return [];
    const markerEnd = { type: MarkerType.ArrowClosed };
    if (isFar) {
      return bundle(graph.links, map.cellOf).map(({ from, to, count }) => ({
        id: `${from} ${to}`, source: from, target: to, markerEnd, selectable: false, className: "quiet", zIndex: -2, style: { strokeWidth: Math.min(14, 3 + count) },
      }));
    }
    const isInside = (link: { from: string; to: string }) => map.cellOf.get(link.from) === map.cellOf.get(link.to);
    const shown = graph.links.length <= MANY_LINKS ? graph.links
      : graph.links.filter((link) => isInside(link) || link.from === chosen || link.to === chosen || (selection?.type === "link" && selection.id === linkId(link)));
    return shown.map((link) => {
      const id = linkId(link);
      const isNear = link.from === chosen || link.to === chosen;
      const tone = isNear ? "near" : near || !isInside(link) ? "quiet" : "";
      return {
        id, source: link.from, target: link.to, markerEnd, className: `${link.certainty} ${tone}`, label: isNear ? link.kind : undefined,
        selected: selection?.type === "link" && selection.id === id, zIndex: isNear ? 2 : 0,
      };
    });
  }, [map, graph, isFar, chosen, near, selection]);

  // The pictures make the map larger. It stays whole in the window until the user moves it.
  const isMoved = useRef(false);
  useEffect(() => {
    if (!map || isMoved.current) return;
    const timer = setTimeout(() => void fitView({ padding: ROOM }), 50);
    return () => clearTimeout(timer);
  }, [map, fitView]);

  // Goes to what was searched for, and shows a page that has just grown.
  const wanted = target && map?.blocks.get(target.id);
  useEffect(() => {
    if (!wanted) return;
    isMoved.current = true;
    // Its neighbours stay in view.
    const [width, height] = [Math.max(1000, wanted.width), Math.max(700, wanted.height)];
    void fitBounds({ x: wanted.x + (wanted.width - width) / 2, y: wanted.y + (wanted.height - height) / 2, width, height }, { padding: 0.05, duration: 500 });
  }, [target?.count, wanted !== undefined]);
  const grown = latest === undefined ? undefined : map?.blocks.get(latest);
  useEffect(() => {
    if (grown) void fitBounds(grown, { padding: 0.03, duration: 300 });
  }, [latest, grown?.x, grown?.y, grown?.width, grown?.height]);

  if (error) return <pre className="message" role="alert">{error}</pre>;
  if (!map) return null;
  return (
    <div className="map" ref={frame} style={{ height: "100%" }}>
      <ReactFlow
        nodes={nodes} edges={edges} nodeTypes={nodeTypes} fitView fitViewOptions={{ padding: ROOM }} minZoom={0.02} maxZoom={3}
        nodesConnectable={false} nodesDraggable={false} onlyRenderVisibleElements={pages.size === 0}
        onInit={({ getZoom }) => zoom(getZoom())} onMove={(_, view) => zoom(view.zoom)}
        onMoveStart={(event) => { if (event) isMoved.current = true; }}
        onNodeClick={(_, node) => {
          isMoved.current = true;
          if (node.type === "block") onSelect({ type: "node", id: node.id });
          if (node.type === "cell") void fitView({ nodes: [{ id: node.id }], padding: 0.08, minZoom: FAR * 1.2, maxZoom: 1.2, duration: 400 });
        }}
        onEdgeClick={(_, edge) => { if (!isFar) onSelect({ type: "link", id: edge.id }); }}
        onPaneClick={() => onSelect(undefined)}
      >
        <Background gap={24} /><Controls showInteractive={false} />
      </ReactFlow>
    </div>
  );
}

/** The whole app as a grid: what it is about from top to bottom, and from the pages to the data from left to right. */
export const MapCanvas = (props: Props) => <ReactFlowProvider><Canvas {...props} /></ReactFlowProvider>;
