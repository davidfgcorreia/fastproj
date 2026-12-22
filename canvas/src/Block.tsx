import { Handle, type Node, type NodeProps, Position } from "@xyflow/react";
import type { Change, GraphNode } from "./api";
import { CHANGE_WORDS } from "./change";
import { LivePage } from "./LivePage";
import type { LiveControls } from "./live";

export type BlockNode = Node<{ block: GraphNode; change?: Change; controls?: LiveControls; isDrawing?: boolean; remarks?: number }, "block">;

export function Block({ data: { block, change, controls, isDrawing, remarks = 0 } }: NodeProps<BlockNode>) {
  return (
    <div className="block" data-kind={block.kind} data-change={change} data-drawing={isDrawing}>
      <Handle type="target" position={Position.Left} />
      <div className="title">
        <small>{block.kind}{block.language !== "new" && ` · ${block.language}`}</small>
        {remarks > 0 ? <b className="remarks">{remarks} {remarks === 1 ? "finding" : "findings"}</b>
          : change && change !== "same" && <b>{CHANGE_WORDS[change]}</b>}
        <strong title={block.label}>{block.label}</strong>
      </div>
      {controls && <LivePage label={block.label} controls={controls} />}
      <Handle type="source" position={Position.Right} />
    </div>
  );
}
