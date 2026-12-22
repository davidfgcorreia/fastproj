import { Handle, type Node, type NodeProps, Position } from "@xyflow/react";
import type { Change, GraphNode } from "./api";
import { CHANGE_WORDS } from "./change";
import { LivePage } from "./LivePage";
import type { LiveControls } from "./live";

export type BlockNode = Node<{ block: GraphNode; change?: Change; controls?: LiveControls }, "block">;

export function Block({ data: { block, change, controls } }: NodeProps<BlockNode>) {
  return (
    <div className="block" data-kind={block.kind} data-change={change}>
      <Handle type="target" position={Position.Left} />
      <div className="title">
        <small>{block.kind} · {block.language}</small>
        {change && change !== "same" && <b>{CHANGE_WORDS[change]}</b>}
        <strong title={block.label}>{block.label}</strong>
      </div>
      {controls && <LivePage label={block.label} controls={controls} />}
      <Handle type="source" position={Position.Right} />
    </div>
  );
}
