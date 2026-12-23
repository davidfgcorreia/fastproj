import { Background, ConnectionMode, Controls, type Edge, Handle, MarkerType, type Node, type NodeProps, Position, ReactFlow, ReactFlowProvider, useReactFlow, type Viewport } from "@xyflow/react";
import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import type { Finding, GraphNode, TicketStatus } from "./api";
import type { Place } from "./design/Chat";
import type { Sketch } from "./design/features";
import { Block, type BlockNode } from "./Block";
import { COLUMN_NAMES, COLUMN_WORDS } from "./flows";
import type { Drawn } from "./gallery";
import type { ShownGraph } from "./simplify";
import { type Box, NODE, type Size } from "./layout";
import { liveSize, type useLivePages } from "./live";
import { Icon } from "./Icons";
import { describeMark, findingsIn, heatIn, type Mark, markOf, type Marks, MARKS, marksIn, marksOf } from "./marks";
import { bundle, type Cell as Area, matrix, type Row } from "./matrix";
import type { Presence } from "./presence";
import { type Area as Chosen, linkId, type Selection } from "./selection";
import { hasChanged } from "./simplify";

/** Where the user was on each map, for when they come back to it. */
const visited = new Map<string, Viewport>();

/** Below this the text of a block cannot be read, so its box only shows a name. */
const FAR = 0.36;
/** The least when going into a box. */
const READABLE = 0.7;
const ROOM = "20px";
/** With more links than this, the ones between boxes only show for the chosen block. */
const MANY_LINKS = 250;
const WIDEST = 300;
const TALLEST = 190;

type LaneNode = Node<{ row: Row; isAside?: boolean; isChosen?: boolean; onChoose?: () => void }, "lane">;
type ColumnNode = Node<{ kind: string; name: string }, "column">;
type CellNode = Node<{ cell: Area; /** From 0 to 3, on a map of what needs care. */ heat?: number; members: Member[]; planned: { added: number; changed: number } | undefined; marks?: Marks; isPlan: boolean; isAside: boolean; isFar: boolean; isFlat: boolean; isChosen: boolean }, "cell">;

/** The letters of the longest part that stays on one line. A name is not made larger than what fits. */
const lettersOf = (name: string) => Math.max(6, ...name.split(/[\s/]/).map((part) => part.length));
/** Lets a path go on in the next line after a slash. */
const breakable = (name: string) => name.replaceAll("/", "/\u200b");
const Lane = ({ data: { row: { name, count, label }, isAside, isChosen, onChoose } }: NodeProps<LaneNode>) => {
  // The last part of a path says the most. The title has all of it.
  const short = name.split("/").at(-1) ?? name;
  return (
    <div className="lane" data-chosen={isChosen} data-aside={isAside} style={{ "--label": `${label}px`, "--letters": short.length } as CSSProperties} title={name}><div><strong>{onChoose ? <button aria-pressed={isChosen} title={`Say what you want for ${name}`} onClick={onChoose}>{short}</button> : short}</strong><span>{count}</span></div></div>
  );
};
const ColumnHead = ({ data: { kind, name } }: NodeProps<ColumnNode>) => (
  <div className="column" data-kind={kind} style={{ "--letters": lettersOf(name) } as CSSProperties}><strong>{name}</strong></div>
);
/** What the addresses of all endpoints start with, such as `/api/v1`. It says nothing about any of them. */
function commonStart(addresses: string[]): string {
  const [first, ...others] = addresses.map((address) => address.split("/"));
  if (!first || others.length === 0) return "";
  let count = 0;
  while (count < first.length - 1 && others.every((parts) => parts[count] === first[count] && parts.length > count + 1)) count += 1;
  return first.slice(0, count).join("/");
}
/** The room of a map on a usual screen, and the height below which a box has room for one line. */
const SCREEN: Size = { width: 940, height: 800 };
const LINE = 58;
/** A name and a count next to each other need this much. */
const BESIDE = 105;
/** More names than this never fit in a box. */
const NAMES = 40;
type Member = { id: string; name: string; mark?: Mark; isOnTrail: boolean; isFresh?: boolean; /** Of an endpoint. */ method?: string; picture?: Drawn };
/** So many pictures are enough to know what a box is about. */
const SHOTS = 6;

/** Real screens say more about a part of the app than names. One of each, and none that is only an icon or a whole page. */
function shotsOf(kind: string, members: Member[]) {
  const seen = new Set<string>();
  return members.filter(({ picture }) => {
    if (!picture || seen.has(picture.file)) return false;
    if (kind === "component" && (picture.width < 180 || picture.height < 60 || picture.width >= 1000)) return false;
    seen.add(picture.file);
    return true;
  }).slice(0, SHOTS);
}
const Cell = ({ data: { cell: { name, kind, place, count }, heat, members, planned, marks, isPlan, isAside, isFar, isFlat, isChosen } }: NodeProps<CellNode>) => {
  const shots = isFar && !isFlat ? shotsOf(kind, members) : [];
  return (
  <div className="cell" data-heat={heat} data-pictures={shots.length > 0} data-kind={kind} data-far={isFar} data-flat={isFlat} data-empty={count === 0} data-planned={planned !== undefined} data-aside={isAside} data-touched={marks !== undefined} data-plan={isPlan} data-chosen={isChosen} style={{ "--letters": lettersOf(name) } as CSSProperties}>
    <Handle type="target" position={Position.Left} />
    <strong>{breakable(name)}</strong><span className="count">{kind === "module" && !isFar && `${place} · `}{planned ? [planned.added > 0 && `${planned.added} new`, planned.changed > 0 && `${planned.changed} to change`].filter(Boolean).join(", ") : `${count}${isFar && isFlat ? "" : ` ${COLUMN_WORDS[kind][count === 1 ? 0 : 1]}`}`}</span>
    {marks && <span className="marks">{MARKS.map((mark) => marks[mark] !== undefined && (
      <span key={mark} data-mark={mark} role="img" aria-label={describeMark(mark, marks[mark], isPlan)} title={describeMark(mark, marks[mark], isPlan)}><Icon name={mark} />{marks[mark]}</span>
    ))}</span>}
    {shots.length > 0 && <div className="shots">{shots.map(({ id, name, picture, mark, isOnTrail }) => <figure key={id} data-member={id} data-mark={mark} data-trail={isOnTrail} title={name} style={{ aspectRatio: picture && `${picture.width} / ${picture.height}` }}><img src={picture?.url} alt={`${name} in the app`} draggable={false} /></figure>)}</div>}
    {isFar && shots.length === 0 && members.length > 0 && <ul>{members.map(({ id, name, method, mark, isOnTrail, isFresh }) => <li key={id} data-member={id} data-fresh={isFresh} data-mark={mark} data-trail={isOnTrail} title={method ? `${method} ${name}` : name}>{method && <i data-method={method}>{method}</i>}{name}</li>)}</ul>}
    <Handle type="source" position={Position.Right} />
  </div>
  );
};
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
  /** Which map this is. The user finds it again as they left it. */
  name?: string;
  drawn: ReadonlyMap<string, Drawn>;
  /** What changed blocks look like now, next to `drawn`. */
  after?: ReadonlyMap<string, Drawn>;
  live: ReturnType<typeof useLivePages>;
  /** The app cannot be started, so no page can be shown live. */
  isStill?: boolean;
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
  /** How much care single blocks need, from 0 to 1. Boxes take the colour of it. */
  heat?: ReadonlyMap<string, number>;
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
    /** What Claude has just added or changed. */
    fresh: ReadonlySet<string>;
    /** While this is the same, blocks stay where they are. */
    drawing_of: string;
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

function Canvas({ graph, name, drawn, after, live, isStill = false, selection, onSelect, target, trail, review, marked, heat, arrange = matrix, onArea, design }: Props) {
  const { fitView, fitBounds, setCenter } = useReactFlow();
  const [isFar, setIsFar] = useState(true);
  /** Dots on paper are about as far apart at every zoom. The distance doubles in steps, so they move with the map. */
  const [dots, setDots] = useState(1);
  const frame = useRef<HTMLDivElement>(null);
  const zoom = (value: number) => {
    frame.current?.style.setProperty("--zoom", String(value));
    setIsFar(value < FAR);
    setDots(2 ** Math.round(Math.log2(1 / value)));
  };
  const { pages, latest } = live;
  const { sketches, drawing, tickets, place, onPlace, fresh, drawing_of } = design ?? {};
  const last = useRef<{ of: string; map: ReturnType<typeof matrix> }>(undefined);
  const isDesigning = design !== undefined;

  const map = useMemo(() => {
    const size = (node: GraphNode): Size => {
      const own = sizeWith(drawn.get(node.id), sketches?.get(node.id) ?? after?.get(node.id));
      if (node.kind !== "page" || ("change" in node && node.change === "removed")) return own;
      const page = pages.get(node.id);
      return page ? liveSize(page) : { width: own.width, height: own.height + 38 };
    };
    const map = arrange(graph, size, isDesigning, drawing_of !== undefined && last.current?.of === drawing_of ? last.current.map : undefined);
    last.current = drawing_of === undefined ? undefined : { of: drawing_of, map };
    return map;
  }, [graph, drawn, after, pages, sketches, isDesigning, arrange, drawing_of]);

  const chosen = selection?.type === "node" ? selection.id : undefined;
  const [hovered, setHovered] = useState<string>();
  const area = hovered ?? (selection?.type === "area" ? selection.id : undefined);
  const near = useMemo(() => {
    if (trail) return new Set(trail);
    if (!chosen) return undefined;
    const links = graph.links.filter((link) => link.from === chosen || link.to === chosen);
    return new Set([chosen, ...links.flatMap((link) => [link.from, link.to])]);
  }, [graph, chosen, trail]);

  /** What is in each box: first what the trail goes through, then what changed, then what has the most connections. */
  const members = useMemo(() => {
    const links = new Map<string, number>();
    for (const { from, to } of graph.links) { links.set(from, (links.get(from) ?? 0) + 1); links.set(to, (links.get(to) ?? 0) + 1); }
    const rank = (node: ShownGraph["nodes"][number]) => (trail?.includes(node.id) || fresh?.has(node.id) ? 1e7 : 0) + (hasChanged(node) ? 1e6 : 0) + (links.get(node.id) ?? 0);
    const all = new Map<string, Member[]>();
    const start = commonStart(graph.nodes.filter(({ kind }) => kind === "endpoint").map(({ label }) => label.replace(/^[A-Z]+ /, "")));
    const [isEndpoint, method] = [(node: GraphNode) => node.kind === "endpoint", (node: GraphNode) => /^[A-Z]+(?= )/.exec(node.label)?.[0]];
    for (const node of [...graph.nodes].sort((a, b) => rank(b) - rank(a))) {
      const cell = map.cellOf.get(node.id);
      if (!cell) continue;
      const own = all.get(cell) ?? [];
      all.set(cell, own);
      if (own.length < NAMES) own.push({ id: node.id, name: node.kind === "module" ? node.label.split("/").at(-1) ?? node.label : isEndpoint(node) ? node.label.replace(/^[A-Z]+ /, "").slice(start.length) || "/" : node.label, method: isEndpoint(node) ? method(node) : undefined, picture: after?.get(node.id) ?? drawn.get(node.id), mark: markOf(node.change), isOnTrail: trail?.includes(node.id) ?? false, isFresh: fresh?.has(node.id) });
    }
    return all;
  }, [graph, map, trail, drawn, after, fresh]);

  const nodes = useMemo<Node[]>(() => {
    const at = ({ x, y, width, height }: { x: number; y: number; width: number; height: number }) => ({ position: { x, y }, width, height });
    const marks = heat ? undefined : marked ? marksIn(marked, map.cellOf) : review && marksOf(graph.nodes, map.cellOf, review.findings, review.reached);
    const heatOf = heat && heatIn(heat, map.cellOf);
    const onTrail = trail && new Set(trail.map((id) => map.cellOf.get(id)));
    const isAside = (cell: string) => (onTrail ? !onTrail.has(cell) : marks !== undefined && !marks.has(cell));
    const planned = new Map<string, { added: number; changed: number }>();
    // How large the map is drawn when all of it is in view.
    const whole = Math.min(SCREEN.width / Math.max(1, ...map.rows.map((row) => row.width)), SCREEN.height / Math.max(1, ...map.rows.map((row) => row.y + row.height)));
    if (!review) for (const node of graph.nodes) {
      const cell = map.cellOf.get(node.id);
      if (!hasChanged(node) || !cell) continue;
      const own = planned.get(cell) ?? { added: 0, changed: 0 };
      own[node.change === "to-add" ? "added" : "changed"] += 1;
      planned.set(cell, own);
    }
    return [
      ...map.rows.map((row): LaneNode => ({ id: row.id, type: "lane", ...at(row), selectable: false, focusable: false, zIndex: -3, data: { row, isAside: map.cells.every((cell) => cell.name !== row.name || isAside(cell.id)), isChosen: place === row.id, onChoose: onPlace && (() => onPlace({ id: row.id, name: `all of ${row.name}` })) } })),
      ...map.columns.map((column): ColumnNode => ({ id: column.id, type: "column", ...at(column), selectable: false, focusable: false, data: { kind: column.column, name: COLUMN_NAMES[column.column] } })),
      ...map.cells.map((cell): CellNode => ({ id: cell.id, type: "cell", ...at(cell), zIndex: -1, selectable: false, ariaLabel: `${cell.name}, ${cell.place}`, data: { cell, isFar, heat: heatOf && (heatOf.get(cell.id) ?? 0), isFlat: cell.height * whole < (cell.width * whole < BESIDE ? LINE / 2 : LINE), members: members.get(cell.id) ?? [], planned: planned.get(cell.id), marks: marks?.get(cell.id), isPlan: review?.presence !== undefined, isAside: isAside(cell.id), isChosen: place === cell.id || (selection?.type === "area" && selection.id === cell.id) } })),
      // An open live page would load again if it left the canvas.
      ...graph.nodes.filter((block) => map.blocks.has(block.id) && (!isFar || pages.has(block.id))).map((block): BlockNode => ({
        id: block.id, type: "block", ...at(map.blocks.get(block.id) ?? { x: 0, y: 0, ...NODE }),
        className: near && !near.has(block.id) ? "aside" : undefined, hidden: false, selected: block.id === chosen, style: isFar ? { visibility: "hidden" } : undefined,
        data: {
          block, change: block.change, picture: drawn.get(block.id)?.url, after: after?.get(block.id)?.url, sketch: sketches?.get(block.id), isBeingDrawn: drawing?.has(block.id), ticket: tickets?.get(block.id), isDrawing: design?.onConnect !== undefined, isFresh: fresh?.has(block.id),
          marks: marked?.get(block.id), remarks: review && findingsIn(block, review.findings).length, isReached: review?.reached.has(block.id), presence: review?.presence?.get(block.id),
          controls: !isStill && block.kind === "page" && block.change !== "to-add" && block.change !== "removed" ? live.controls(block) : undefined,
        },
      })),
    ];
  }, [map, graph, isFar, drawn, after, pages, chosen, near, sketches, drawing, tickets, place, isDesigning, review, marked, heat, selection, trail, members]);

  const steps = useMemo(() => new Set(trail?.slice(1).map((id, index) => `${trail[index]} ${id}`)), [trail]);
  const bundles = useMemo(() => bundle(graph.links, map.cellOf), [graph, map]);
  const edges = useMemo<Edge[]>(() => {
    const markerEnd = { type: MarkerType.ArrowClosed, width: 14, height: 14 };
    if (isFar) {
      // All of them at once would only be noise. Those along a row tell how the app works. Pointing at a box shows its own.
      const rowOf = new Map(map.cells.map((cell) => [cell.id, cell]));
      const isAlong = (from: string, to: string) => {
        const [one, other] = [rowOf.get(from), rowOf.get(to)];
        return one !== undefined && other !== undefined && one.y === other.y && one.x < other.x && !map.cells.some((cell) => cell.y === one.y && cell.x > one.x && cell.x < other.x);
      };
      const onWay = new Set(trail?.map((id) => map.cellOf.get(id)));
      const isFiles = graph.nodes[0]?.kind === "module";
      return bundles.filter(({ from, to }) => area === from || area === to || (trail && onWay.has(from) && onWay.has(to)) || (!trail && !area && !isFiles && isAlong(from, to))).map(({ from, to, count, hasChanged }) => {
        const isUsual = !trail && area === undefined;
        const isNear = trail ? trail.some((id, index) => index > 0 && map.cellOf.get(trail[index - 1] ?? "") === from && map.cellOf.get(id) === to) : from === area || to === area;
        return {
          id: `${from} ${to}`, source: from, target: to, markerEnd: { ...markerEnd, color: isUsual ? "var(--muted)" : "var(--focus)" }, selectable: false, className: isUsual ? "usual" : isNear ? (review && hasChanged ? "near added" : "near") : "faint",
          zIndex: isNear ? 1 : -2, style: { strokeWidth: `calc(${Math.min(4, 1.25 + count / 6)}px / var(--zoom))` },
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
  }, [map, bundles, graph, isFar, chosen, near, selection, area, review, trail, steps]);

  // The pictures make the map larger. It stays whole in the window until the user moves it.
  const before = useRef(name === undefined ? undefined : visited.get(name)).current;
  /** The first look at a block is there at once. The own fit of the canvas would come after it and undo it. */
  const startsAtBlock = useRef(target !== undefined).current;
  const isMoved = useRef(before !== undefined || startsAtBlock);
  useEffect(() => {
    // It may have gone to a block in the meantime.
    const timer = setTimeout(() => { if (!isMoved.current) void fitView({ padding: ROOM }); }, 50);
    return () => clearTimeout(timer);
  }, [map, fitView]);

  // Goes to what was searched for, and shows a page that has just grown.
  const [isReady, setIsReady] = useState(false);
  const goal = useMemo(() => {
    if (!isReady || !target) return undefined;
    // From far enough away to see several boxes, the boxes are what there is to see.
    const cells = new Set(target.ids.flatMap((id) => map.cellOf.get(id) ?? []));
    // With them come the names of their rows, which stand at the left.
    const names = map.rows.filter(({ name }) => map.cells.some((cell) => cells.has(cell.id) && cell.name === name)).map(({ x, y, label }) => ({ x, y, width: label, height: 1 }));
    return union(cells.size > 1 ? [...names, ...map.cells.filter(({ id }) => cells.has(id))] : target.ids.flatMap((id) => map.blocks.get(id) ?? []));
  }, [isReady, target, map]);
  // New pictures move the blocks. The view follows until the user moves it.
  const reached = useRef<{ count: number; isLeft: boolean }>({ count: 0, isLeft: false });
  useEffect(() => {
    if (!goal || !target) return;
    const isFirst = reached.current.count === 0;
    if (reached.current.count !== target.count) reached.current = { count: target.count, isLeft: false };
    if (reached.current.isLeft) return;
    isMoved.current = true;
    // Its neighbours stay in view.
    const [width, height] = isDesigning ? [Math.max(1500, goal.width), Math.max(1000, goal.height)] : [Math.max(1000, goal.width), Math.max(700, goal.height)];
    void fitBounds({ x: goal.x + (goal.width - width) / 2, y: goal.y + (goal.height - height) / 2, width, height }, { padding: "4%", duration: isFirst && startsAtBlock ? 0 : 500 });
  }, [target?.count, goal?.x, goal?.y, goal?.width, goal?.height]);
  const grown = latest === undefined ? undefined : map.blocks.get(latest);
  useEffect(() => {
    if (grown) void fitBounds(grown, { padding: "2%", duration: 300 });
  }, [latest, grown?.x, grown?.y, grown?.width, grown?.height]);

  /** Near enough to read the blocks, but not so near that a small box fills the window. */
  const enter = ({ x, y, width, height }: Area) => {
    const window = frame.current;
    if (!window) return;
    const zoom = Math.min(1.2, Math.max(READABLE, 0.92 * Math.min(window.clientWidth / width, window.clientHeight / height)));
    // A box that does not fit is read from its corner.
    const middle = (start: number, size: number, room: number) => start + Math.min(size, 0.92 * room / zoom) / 2;
    void setCenter(middle(x, width, window.clientWidth), middle(y, height, window.clientHeight), { zoom, duration: 400 });
  };
  const choose = (cell: Area) => {
    onPlace?.({ id: cell.id, name: `${cell.place} of ${cell.name}` });
    if (cell.count > 0) onArea?.({ id: cell.id, name: cell.name, place: cell.place, blocks: graph.nodes.filter((node) => map.cellOf.get(node.id) === cell.id).map((node) => node.id) });
  };

  return (
    <div className="map" data-paper={design !== undefined} ref={frame} style={{ height: "100%" }}>
      <ReactFlow
        nodes={nodes} edges={edges} nodeTypes={nodeTypes} fitView={!before && !startsAtBlock} defaultViewport={before} fitViewOptions={{ padding: ROOM }} minZoom={0.02} maxZoom={3}
        nodesConnectable={design?.onConnect !== undefined} connectionMode={ConnectionMode.Loose} connectionRadius={40} deleteKeyCode={null} nodesDraggable={false}
        onConnect={({ source, target }) => design?.onConnect?.(source, target)} onlyRenderVisibleElements={pages.size === 0}
        onInit={({ getZoom }) => { zoom(getZoom()); setTimeout(() => setIsReady(true), 30); }} onMove={(_, view) => zoom(view.zoom)} onMoveEnd={(_, view) => { if (name !== undefined && isMoved.current) visited.set(name, view); }}
        onMoveStart={(event) => { if (event) { isMoved.current = true; reached.current.isLeft = true; } }}
        onNodeClick={(event, node) => {
          isMoved.current = true;
          reached.current.isLeft = true;
          if (node.type === "block") onSelect({ type: "node", id: node.id });
          if (node.type !== "cell") return;
          const { cell } = node.data as CellNode["data"];
          // A name in a box is a block, only seen from far away.
          const member = event.target instanceof Element ? event.target.closest("[data-member]")?.getAttribute("data-member") : null;
          const box = member ? map.blocks.get(member) : undefined;
          if (member && box) {
            onSelect({ type: "node", id: member });
            void setCenter(box.x + box.width / 2, box.y + box.height / 2, { zoom: READABLE, duration: 400 });
            return;
          }
          choose(cell);
          if (cell.count > 0) enter(cell);
        }}
        onNodeMouseEnter={(_, node) => { if (node.type === "cell") setHovered(node.id); }} onNodeMouseLeave={() => setHovered(undefined)}
        onEdgeClick={(_, edge) => { if (!isFar) onSelect({ type: "link", id: edge.id }); }}
        onPaneClick={() => onSelect(undefined)}
      >
        {design && <Background gap={22 * dots} size={2 * dots} />}
        <Controls showInteractive={false} />
      </ReactFlow>
    </div>
  );
}

/** The whole app as a grid: what it is about from top to bottom, and from the pages to the data from left to right. */
export const MapCanvas = (props: Props) => <ReactFlowProvider><Canvas {...props} /></ReactFlowProvider>;
