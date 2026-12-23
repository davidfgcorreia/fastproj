const kindOf = (id: string) => id.slice(0, id.indexOf(":"));
const nameOf = (id: string) => id.slice(id.indexOf(":") + 1);

/** The blocks that a text goes through, in its order. */
export const Way = ({ blocks, onOpen }: { blocks: string[]; onOpen: (id: string) => void }) => (
  <ol className="trail">{blocks.map((block) => (
    <li key={block}><p className="kind" data-kind={kindOf(block)}>{kindOf(block)}</p><button onClick={() => onOpen(block)}><strong>{nameOf(block)}</strong></button></li>
  ))}</ol>
);
