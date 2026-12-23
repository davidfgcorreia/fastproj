import { Handle, type Node, type NodeProps, Position } from "@xyflow/react";
import type { Change, GraphNode, TicketStatus } from "./api";
import { CHANGE_WORDS } from "./change";
import { Mockup } from "./design/Mockup";
import { type Sketch, STATUS_WORDS } from "./design/features";
import { LivePage } from "./LivePage";
import type { LiveControls } from "./live";
import type { Mark } from "./marks";
import type { Presence } from "./presence";

export type BlockNode = Node<{ block: GraphNode; change?: Change; controls?: LiveControls; isDrawing?: boolean; isFresh?: boolean; remarks?: number; marks?: Mark[]; isReached?: boolean; presence?: Presence; picture?: string; after?: string; sketch?: Sketch; isBeingDrawn?: boolean; ticket?: { number: number; status: TicketStatus } }, "block">;

const MARK_WORDS: Partial<Record<Mark, string>> = { busy: "Changes often", untested: "No test", unused: "Not used" };

const describe = ({ agent, verb, isNow, edits }: Presence) => (
  isNow ? `${agent} ${agent === "agent" ? `is ${verb}` : verb}` : `${edits} ${edits === 1 ? "edit" : "edits"}`
);

export function Block({ data: { block, change, controls, isDrawing, isFresh, remarks = 0, marks, isReached, presence, picture, after, sketch, isBeingDrawn, ticket } }: NodeProps<BlockNode>) {
  const isFile = block.kind === "module";
  return (
    <div className="block" data-kind={block.kind} data-change={change} data-drawing={isDrawing} data-fresh={isFresh} data-status={ticket?.status} data-present={presence?.isNow ? "now" : undefined}>
      <Handle type="target" position={Position.Left} />
      <div className="title">
        <small>{isFile ? `${block.label.split("/").at(-2) ?? "Top folder"} · ${block.end} ${block.end === 1 ? "line" : "lines"}` : `${block.kind}${block.language === "new" ? "" : ` · ${block.language}`}`}</small>
        {marks ? <b className="remarks">{marks.map((mark) => MARK_WORDS[mark]).join(" · ")}</b> : ticket ? <b>#{ticket.number} {STATUS_WORDS[ticket.status]}</b> : presence && (presence.isNow || presence.edits > 0) ? <b>{describe(presence)}</b> : remarks > 0 ? <b className="remarks">{remarks} {remarks === 1 ? "finding" : "findings"}</b>
          : change && change !== "same" ? <b>{CHANGE_WORDS[change]}</b> : isReached && <b className="quiet">Can notice it</b>}
        <strong title={block.label}>{isFile ? block.label.split("/").at(-1) : block.label}</strong>
      </div>
      {!controls?.live && (picture || after || sketch) && (
        <div className="looks">
          {picture && <figure>{(sketch || change === "changed") && <figcaption>{sketch ? "Today" : "Before"}</figcaption>}<img className="drawn" src={picture} alt={`${block.label} in the app`} draggable={false} /></figure>}
          {after && <figure>{(picture || change === "changed") && <figcaption>After</figcaption>}<img className="drawn" src={after} alt={`${block.label} after the change`} draggable={false} /></figure>}
          {sketch && <figure>{picture && <figcaption>After</figcaption>}<Mockup sketch={sketch} label={block.label} /></figure>}
        </div>
      )}
      {isBeingDrawn && <small className="quiet">Drawing how it will look…</small>}
      {controls && <LivePage label={block.label} controls={controls} />}
      <Handle type="source" position={Position.Right} />
    </div>
  );
}
