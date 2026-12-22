import { Handle, type Node, type NodeProps, Position } from "@xyflow/react";
import type { Change, GraphNode } from "./api";
import { CHANGE_WORDS } from "./change";
import { LivePage } from "./LivePage";
import type { LiveControls } from "./live";
import type { Presence } from "./presence";

export type BlockNode = Node<{ block: GraphNode; change?: Change; controls?: LiveControls; isDrawing?: boolean; remarks?: number; presence?: Presence; picture?: string }, "block">;

const describe = ({ agent, verb, isNow, edits }: Presence) => (
  isNow ? `${agent} ${agent === "agent" ? `is ${verb}` : verb}` : `${edits} ${edits === 1 ? "edit" : "edits"}`
);

export function Block({ data: { block, change, controls, isDrawing, remarks = 0, presence, picture } }: NodeProps<BlockNode>) {
  return (
    <div className="block" data-kind={block.kind} data-change={change} data-drawing={isDrawing} data-present={presence?.isNow ? "now" : undefined}>
      <Handle type="target" position={Position.Left} />
      <div className="title">
        <small>{block.kind}{block.language !== "new" && ` · ${block.language}`}</small>
        {presence && (presence.isNow || presence.edits > 0) ? <b>{describe(presence)}</b> : remarks > 0 ? <b className="remarks">{remarks} {remarks === 1 ? "finding" : "findings"}</b>
          : change && change !== "same" && <b>{CHANGE_WORDS[change]}</b>}
        <strong title={block.label}>{block.label}</strong>
      </div>
      {picture && !controls?.live && <img className="drawn" src={picture} alt={`${block.label} in the app`} draggable={false} />}
      {controls && <LivePage label={block.label} controls={controls} />}
      <Handle type="source" position={Position.Right} />
    </div>
  );
}
