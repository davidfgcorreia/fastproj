import { Background, ConnectionMode, Controls, type Edge, Handle, MarkerType, type Node, type NodeProps, Position, ReactFlow, ReactFlowProvider, useReactFlow } from "@xyflow/react";
import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import type { Finding, GraphNode, TicketStatus } from "./api";
import type { Place } from "./design/Chat";
import type { Sketch } from "./design/features";
import { Block, type BlockNode } from "./Block";
import { COLUMN_NAMES } from "./flows";
import type { Drawn } from "./gallery";
import type { ShownGraph } from "./simplify";
import { type Box, NODE, type Size } from "./layout";
import { liveSize, type useLivePages } from "./live";
import { Icon } from "./Icons";
import { describeMark, findingsIn, type Mark, type Marks, MARKS, marksIn, marksOf } from "./marks";
import { bundle, type Cell as Area, type Matrix, matrix, type Row } from "./matrix";
import type { Presence } from "./presence";
import { type Area as Chosen, linkId, type Selection } from "./selection";
import { hasChanged } from "./simplify";

/** Below this the text of a block cannot be read, so its box only shows a name. */
const FAR = 0.36;
const ROOM = "20px";
/** With more links than this, the ones between boxes only show for the chosen block. */
const MANY_LINKS = 250;
const WIDEST = 300;
const TALLEST = 190;

type LaneNode = Node<{ row: Row; isAside?: boolean; isChosen?: boolean; onChoose?: () => void }, "lane">;
type ColumnNode = Node<{ kind: string; name: string }, "column">;
type CellNode = Node<{ cell: Area; planned: number; marks?: Marks; isPlan: boolean; isAside: boolean; isFar: boolean; isChosen: boolean }, "cell">;

/** The letters of the longest part that stays on one line. A name is not made larger than what fits. */
const lettersOf = (name: string) => Math.max(6, ...name.split(/[\s/]/).map((part) => part.length));
/** Lets a path go on in the next line after a slash. */
const breakable = (name: string) => name.replaceAll("/", "/\u200b");
const Lane = ({ data: { row: { name, count, label }, isAside, isChosen, onChoose } }: NodeProps<LaneNode>) => (
  <div className="lane" data-chosen={isChosen} data-aside={isAside} style={{ "--label": `${label}px`, "--letters": lettersOf(name) } as CSSProperties}><div><strong>{onChoose ? <button aria-pressed={isChosen} title={`Say what you want for ${name}`} onClick={onChoose}>{breakable(name)}</button> : breakable(name)}</strong><span>{count}</span></div></div>
);
const ColumnHead = ({ data: { kind, name } }: NodeProps<ColumnNode>) => (
  <div className="column" data-kind={kind} style={{ "--letters": lettersOf(name) } as CSSProperties}><strong>{name}</strong></div>
);
/** A box this much wider than it is high has its name and the rest next to each other. */
const FLAT = 3;
const Cell = ({ data: { cell: { name, kind, place, count, width, height }, planned, marks, isPlan, isAside, isFar, isChosen } }: NodeProps<CellNode>) => (
  <div className="cell" data-kind={kind} data-far={isFar} data-flat={width > FLAT * height} data-empty={count === 0} data-planned={planned > 0} data-aside={isAside} data-touched={marks !== undefined} data-plan={isPlan} data-chosen={isChosen} style={{ "--letters": lettersOf(name) } as CSSProperties}>
    <Handle type="target" position={Position.Left} />
    <strong>{breakable(name)}</strong><span className="count">{kind === "module" ? `${isFar ? "" : `${place} · `}${count} ${count === 1 ? "file" : "files"}` : `${place} · ${count}`}{planned > 0 && `, ${planned} in this design`}</span>
    {marks && <span className="marks">{MARKS.map((mark) => marks[mark] !== undefined && (
      <span key={mark} data-mark={mark} role="img" aria-label={describeMark(mark, marks[mark], isPlan)} title={describeMark(mark, marks[mark], isPlan)}><Icon name={mark} />{marks[mark]}</span>
    ))}</span>}
    <Handle type="source" position={Position.Right} />
  </div>
);
const nodeTypes = { block: Block, lane: Lane, column: ColumnHead, cell: Cell };

/** How large a block is with its picture in it. Small pictures keep their size. */
function sizeOf(picture: Size | undefined): Size {
  if (!picture) return NODE;
  const scale = Math.min(1, WIDEST / picture.width, TALLEST / picture.height);
  return { width: Math.max(NODE.width, picture.width * scale + 30), height: NODE.height + 8 + Math.max(24, picture.height * scale) };
}

/** The smallest box around all of them. */
function union(boxes: Box[]): Box | undefined {
  if (boxes.length === 0) return undefined;
  const [x, y] = [Math.min(...boxes.map((box) => box.x)), Math.min(...boxes.map((box) => box.y))];
  return { x, y, width: Math.max(...boxes.map((box) => box.x + box.width)) - x, height: Math.max(...boxes.map((box) => box.y + box.height)) - y };
}

type Props = {
  graph: ShownGraph;
  drawn: ReadonlyMap<string, Drawn>;
  /** What changed blocks look like now, next to `drawn`. */
  after?: ReadonlyMap<string, Drawn>;
  live: ReturnType<typeof useLivePages>;
  selection: Selection | undefined;
  onSelect: (selection: Selection | undefined) => void;
  /** Blocks to go to. `count` makes the same ones new again. */
  target: { ids: string[]; count: number } | undefined;
  /** Blocks on a way through the app, in order. The others are faded. */
  trail?: string[];
  /** What the map shows about the work of an agent. */
  review?: { findings: Finding[]; reached: ReadonlySet<string>; presence: ReadonlyMap<string, Presence> | undefined };
  /** What to say about single blocks, by id. */
  marked?: ReadonlyMap<string, Mark[]>;
  /** Where everything goes. The rows and columns of an app when it is left out. */
  arrange?: typeof matrix;
  /** Called when the user goes into a box. */
  onArea?: (area: Chosen) => void;
  /** What the map needs when it is designed on. */
  design?: {
    sketches: ReadonlyMap<string, Sketch>;
    /** Blocks whose mockup is being drawn. */
    drawing: ReadonlySet<string>;
    tickets: ReadonlyMap<string, { number: number; status: TicketStatus }>;
    place: string | undefined;
    onPlace: (place: Place) => void;
    onConnect: ((from: string, to: string) => void) | undefined;
  };
};

const gap = 12;
/** A block that changes shows how it is and how it will be, next to each other. */
function sizeWith(picture: Drawn | undefined, next: Size | undefined): Size {
  if (!next) return sizeOf(picture);
  const [before, after] = [picture && sizeOf(picture), sizeOf(next)];
  return { width: after.width + (before ? before.width + gap : 0), height: Math.max(after.height, before?.height ?? 0) + (before ? 20 : 0) };
}

function Canvas({ graph: wanted, drawn, after, live, selection, onSelect, target, trail, review, marked, arrange = matrix, onArea, design }: Props) {
  const [placed, setPlaced] = useState<{ graph: ShownGraph; map: Matrix }>();
  const [error, setError] = useState<string>();
  const { fitView, fitBounds, setCenter } = useReactFlow();
  const [isFar, setIsFar] = useState(true);
  const frame = useRef<HTMLDivElement>(null);
  const zoom = (value: number) => {
    frame.current?.style.setProperty("--zoom", String(value));
    setIsFar(value < FAR);
  };
  const { pages, latest } = live;
  const { sketches, drawing, tickets, place, onPlace } = design ?? {};
  const isDesigning = design !== undefined;

  useEffect(() => {
    let isCurrent = true;
    const size = (node: GraphNode): Size => {
      const own = sizeWith(drawn.get(node.id), sketches?.get(node.id) ?? after?.get(node.id));
      if (node.kind !== "page" || ("change" in node && node.change === "removed")) return own;
      const page = pages.get(node.id);
      return page ? liveSize(page) : { width: own.width, height: own.height + 38 };
    };
    arrange(wanted, size, isDesigning).then((map) => isCurrent && setPlaced({ graph: wanted, map }), (reason: Error) => isCurrent && setError(reason.message));
    return () => { isCurrent = false; };
  }, [wanted, drawn, after, pages, sketches, isDesigning, arrange]);

  // The old map stays until the new one is ready, so the user keeps their place.
  const map = placed?.map;
  const graph = placed?.graph ?? wanted;
  const chosen = selection?.type === "node" ? selection.id : undefined;
  const [hovered, setHovered] = useState<string>();
  const area = hovered ?? (selection?.type === "area" ? selection.id : undefined);
  const near = useMemo(() => {
    if (trail) return new Set(trail);
    if (!chosen) return undefined;
    const links = graph.links.filter((link) => link.from === chosen || link.to === chosen);
    return new Set([chosen, ...links.flatMap((link) => [link.from, link.to])]);
  }, [graph, chosen, trail]);

  const nodes = useMemo<Node[]>(() => {
    if (!map) return [];
    const at = ({ x, y, width, height }: { x: number; y: number; width: number; height: number }) => ({ position: { x, y }, width, height });
    const marks = marked ? marksIn(marked, map.cellOf) : review && marksOf(graph.nodes, map.cellOf, review.findings, review.reached);
    const onTrail = trail && new Set(trail.map((id) => map.cellOf.get(id)));
    const isAside = (cell: string) => (onTrail ? !onTrail.has(cell) : marks !== undefined && !marks.has(cell));
    const planned = new Map<string, number>();
    if (!review) for (const node of graph.nodes) {
      const cell = map.cellOf.get(node.id);
      if (hasChanged(node) && cell) planned.set(cell, (planned.get(cell) ?? 0) + 1);
    }
    return [
      ...map.rows.map((row): LaneNode => ({ id: row.id, type: "lane", ...at(row), selectable: false, focusable: false, zIndex: -3, data: { row, isAside: map.cells.every((cell) => cell.name !== row.name || isAside(cell.id)), isChosen: place === row.id, onChoose: onPlace && (() => onPlace({ id: row.id, name: `the flow ${row.name}` })) } })),
      ...map.columns.map((column): ColumnNode => ({ id: column.id, type: "column", ...at(column), selectable: false, focusable: false, data: { kind: column.column, name: COLUMN_NAMES[column.column] } })),
      ...map.cells.map((cell): CellNode => ({ id: cell.id, type: "cell", ...at(cell), zIndex: -1, selectable: false, ariaLabel: `${cell.name}, ${cell.place}`, data: { cell, isFar, planned: planned.get(cell.id) ?? 0, marks: marks?.get(cell.id), isPlan: review?.presence !== undefined, isAside: isAside(cell.id), isChosen: place === cell.id || (selection?.type === "area" && selection.id === cell.id) } })),
      // An open live page would load again if it left the canvas.
      ...graph.nodes.filter((block) => map.blocks.has(block.id) && (!isFar || pages.has(block.id))).map((block): BlockNode => ({
        id: block.id, type: "block", ...at(map.blocks.get(block.id) ?? { x: 0, y: 0, ...NODE }),
        className: near && !near.has(block.id) ? "aside" : undefined, hidden: false, selected: block.id === chosen, style: isFar ? { visibility: "hidden" } : undefined,
        data: {
          block, change: block.change, picture: drawn.get(block.id)?.url, after: after?.get(block.id)?.url, sketch: sketches?.get(block.id), isBeingDrawn: drawing?.has(block.id), ticket: tickets?.get(block.id), isDrawing: design?.onConnect !== undefined,
          marks: marked?.get(block.id), remarks: review && findingsIn(block, review.findings).length, isReached: review?.reached.has(block.id), presence: review?.presence?.get(block.id),
          controls: block.kind === "page" && block.change !== "to-add" && block.change !== "removed" ? live.controls(block) : undefined,
        },
      })),
    ];
  }, [map, graph, isFar, drawn, after, pages, chosen, near, sketches, drawing, tickets, place, isDesigning, review, marked, selection, trail]);

  const steps = useMemo(() => new Set(trail?.slice(1).map((id, index) => `${trail[index]} ${id}`)), [trail]);
  const edges = useMemo<Edge[]>(() => {
    if (!map) return [];
    const markerEnd = { type: MarkerType.ArrowClosed };
    if (isFar) {
      return bundle(graph.links, map.cellOf).map(({ from, to, count, hasChanged }) => {
        const isNear = trail ? trail.some((id, index) => index > 0 && map.cellOf.get(trail[index - 1] ?? "") === from && map.cellOf.get(id) === to) : from === area || to === area;
        return {
          id: `${from} ${to}`, source: from, target: to, markerEnd, selectable: false, className: isNear ? "near" : area || trail ? "faint" : review && hasChanged ? "added" : "quiet",
          zIndex: isNear ? 1 : -2, style: { strokeWidth: Math.min(14, 3 + count) },
        };
      });
    }
    const isInside = (link: { from: string; to: string }) => map.cellOf.get(link.from) === map.cellOf.get(link.to);
    const isFiles = graph.nodes[0]?.kind === "module";
    const shown = isFiles ? graph.links.filter((link) => link.from === chosen || link.to === chosen)
      : !review && graph.links.length <= MANY_LINKS ? graph.links
      : graph.links.filter((link) => isInside(link) || hasChanged(link) || steps.has(`${link.from} ${link.to}`) || link.from === chosen || link.to === chosen || (selection?.type === "link" && selection.id === linkId(link)));
    return shown.map((link) => {
      const id = linkId(link);
      const isNear = trail ? steps.has(`${link.from} ${link.to}`) : link.from === chosen || link.to === chosen;
      const tone = isNear ? "near" : near || !isInside(link) ? "quiet" : "";
      return {
        id, source: link.from, target: link.to, markerEnd, className: `${link.certainty} ${hasChanged(link) ? (link.change === "removed" ? "removed" : "added") : tone}`, label: isNear && !isFiles ? link.kind : undefined,
        selected: selection?.type === "link" && selection.id === id, zIndex: isNear ? 2 : 0,
      };
    });
  }, [map, graph, isFar, chosen, near, selection, area, review, trail, steps]);

  // The pictures make the map larger. It stays whole in the window until the user moves it.
  const isMoved = useRef(false);
  useEffect(() => {
    if (!map || isMoved.current) return;
    const timer = setTimeout(() => void fitView({ padding: ROOM }), 50);
    return () => clearTimeout(timer);
  }, [map, fitView]);

  // Goes to what was searched for, and shows a page that has just grown.
  const goal = target && union(target.ids.flatMap((id) => map?.blocks.get(id) ?? []));
  // New pictures move the blocks. The view follows until the user moves it.
  const reached = useRef<{ count: number; isLeft: boolean }>({ count: 0, isLeft: false });
  useEffect(() => {
    if (!goal || !target) return;
    if (reached.current.count !== target.count) reached.current = { count: target.count, isLeft: false };
    if (reached.current.isLeft) return;
    isMoved.current = true;
    // Its neighbours stay in view.
    const [width, height] = [Math.max(1000, goal.width), Math.max(700, goal.height)];
    void fitBounds({ x: goal.x + (goal.width - width) / 2, y: goal.y + (goal.height - height) / 2, width, height }, { padding: 0.08, duration: 500 });
  }, [target?.count, goal?.x, goal?.y, goal?.width, goal?.height]);
  const grown = latest === undefined ? undefined : map?.blocks.get(latest);
  useEffect(() => {
    if (grown) void fitBounds(grown, { padding: 0.03, duration: 300 });
  }, [latest, grown?.x, grown?.y, grown?.width, grown?.height]);

  /** Near enough to read the blocks, but not so near that a small box fills the window. */
  const enter = ({ x, y, width, height }: Area) => {
    const window = frame.current;
    if (!window) return;
    const zoom = Math.min(1.2, Math.max(FAR * 1.2, 0.92 * Math.min(window.clientWidth / width, window.clientHeight / height)));
    void setCenter(x + width / 2, y + height / 2, { zoom, duration: 400 });
  };
  const choose = (cell: Area) => {
    onPlace?.({ id: cell.id, name: `${cell.place} of ${cell.name}` });
    if (cell.count > 0) onArea?.({ id: cell.id, name: cell.name, place: cell.place, blocks: graph.nodes.filter((node) => map?.cellOf.get(node.id) === cell.id).map((node) => node.id) });
  };

  if (error) return <pre className="message" role="alert">{error}</pre>;
  if (!map) return null;
  return (
    <div className="map" ref={frame} style={{ height: "100%" }}>
      <ReactFlow
        nodes={nodes} edges={edges} nodeTypes={nodeTypes} fitView fitViewOptions={{ padding: ROOM }} minZoom={0.02} maxZoom={3}
        nodesConnectable={design?.onConnect !== undefined} connectionMode={ConnectionMode.Loose} connectionRadius={40} deleteKeyCode={null} nodesDraggable={false}
        onConnect={({ source, target }) => design?.onConnect?.(source, target)} onlyRenderVisibleElements={pages.size === 0}
        onInit={({ getZoom }) => zoom(getZoom())} onMove={(_, view) => zoom(view.zoom)}
        onMoveStart={(event) => { if (event) { isMoved.current = true; reached.current.isLeft = true; } }}
        onNodeClick={(_, node) => {
          isMoved.current = true;
          reached.current.isLeft = true;
          if (node.type === "block") onSelect({ type: "node", id: node.id });
          if (node.type !== "cell") return;
          const { cell } = node.data as CellNode["data"];
          choose(cell);
          if (cell.count > 0) enter(cell);
        }}
        onNodeMouseEnter={(_, node) => { if (node.type === "cell") setHovered(node.id); }} onNodeMouseLeave={() => setHovered(undefined)}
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
