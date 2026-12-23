import { useState } from "react";
import { type Design, type DesignBlock, drawMockup, type Feature, type Graph } from "../api";
import type { Drawn } from "../gallery";
import { linkId } from "../selection";
import type { Sketch } from "./features";
import { Mockup } from "./Mockup";
import { connect, type DrawnKind, editBlock, idOf, linkKinds, NAMES, nameProblem, removeBlock, sameLink } from "./model";

const lines = (text: string) => text.split("\n").map((line) => line.trim()).filter(Boolean);

/** A field that is saved when the user leaves it. */
export function Field({ label, hint, value, rows, isLocked, isFirst = false, onSave, check }: {
  label: string; hint?: string; value: string; rows?: number; isLocked: boolean; /** The user writes here next. */ isFirst?: boolean; onSave: (value: string) => void; check?: (value: string) => string | undefined;
}) {
  const [problem, setProblem] = useState<string>();
  const props = {
    defaultValue: value, disabled: isLocked, autoFocus: isFirst,
    onFocus: ({ target }: { target: HTMLInputElement | HTMLTextAreaElement }) => { if (isFirst) target.select(); },
    onKeyDown: (event: { key: string; currentTarget: HTMLElement }) => { if (event.key === "Enter" && !rows) event.currentTarget.blur(); },
    onBlur: ({ target }: { target: { value: string } }) => {
      const now = target.value.trim();
      const wrong = check?.(now);
      setProblem(wrong);
      if (!wrong && now !== value) onSave(now);
    },
  };
  return (
    <label className="field">
      {label}{hint && <small>{hint}</small>}
      {rows ? <textarea rows={rows} {...props} /> : <input {...props} />}
      {problem && <small role="alert">{problem}</small>}
    </label>
  );
}

/** Links that the design adds, and a way to add one without dragging. */
export function Links({ id, design, graph, isLocked, onDesign }: { id: string; design: Design; graph: Graph; isLocked: boolean; onDesign: (design: Design) => void }) {
  const kind = id.slice(0, id.indexOf(":")) as DrawnKind;
  const name = (other: string) => other.slice(other.indexOf(":") + 1);
  const all = [...new Set([...design.blocks.map(idOf), ...graph.nodes.map((node) => node.id)])];
  const targets = all.filter((other) => {
    const otherKind = other.slice(0, other.indexOf(":")) as DrawnKind;
    return other !== id && linkKinds(kind, otherKind).length + linkKinds(otherKind, kind).length > 0;
  });
  const drawn = design.links.filter((link) => link.from === id || link.to === id);
  return (
    <>
      <h3>New links</h3>
      <ul>{drawn.map((link) => (
        <li key={linkId(link)} className="row">
          <span>{name(link.from)} <em>{link.kind === "http" ? "requests" : link.kind}</em> {name(link.to)}</span>
          {!isLocked && <button className="action" onClick={() => onDesign({ ...design, links: design.links.filter((other) => !sameLink(other, link)) })}>Remove</button>}
        </li>
      ))}</ul>
      {!isLocked && (
        <label className="field">Connect to
          <select value="" onChange={(event) => onDesign(connect(design, graph, id, event.target.value))}>
            <option value="">Choose a block</option>
            {targets.map((other) => <option key={other} value={other}>{other.replace(":", ": ")}</option>)}
          </select>
        </label>
      )}
    </>
  );
}

function Look({ feature, block, today, sketch, isLocked, onDrawing }: {
  feature: Feature; block: DesignBlock; today: Drawn | undefined; sketch: Sketch | undefined; isLocked: boolean; onDrawing: () => void;
}) {
  const [wish, setWish] = useState("");
  const [error, setError] = useState<string>();
  const id = idOf(block);
  const state = feature.mockups[id];
  const isDrawing = state?.name === "drawing";
  const draw = () => drawMockup(feature.id, id, wish).then(() => { setWish(""); onDrawing(); }, (reason: Error) => setError(reason.message));
  return (
    <>
      {today && <figure><figcaption>Today</figcaption><img className="drawn" src={today.url} alt={`${block.label} today`} /></figure>}
      {sketch && <figure><figcaption>{today ? "After the change" : "How it will look"}</figcaption><Mockup sketch={sketch} label={block.label} /></figure>}
      {isDrawing && <p role="status" className="quiet">Claude draws how it will look…</p>}
      {state?.name === "failed" && <p role="alert">It could not be drawn: {state.problem}</p>}
      {!isLocked && !isDrawing && (
        <form className="row" onSubmit={(event) => { event.preventDefault(); void draw(); }}>
          {sketch && <input aria-label="What should look different" placeholder="What should look different?" value={wish} onChange={(event) => setWish(event.target.value)} />}
          <button className="action" disabled={sketch !== undefined && !wish.trim()}>{sketch ? "Draw again" : "Draw how it will look"}</button>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
    </>
  );
}

/** The part of the app a new block belongs to. It is a row of the map. */
function Row({ row, rows, isLocked, onRow }: { row: string; rows: string[]; isLocked: boolean; onRow: (row: string) => void }) {
  const [isNaming, setIsNaming] = useState(false);
  if (isNaming) return <Field label="Name of the new row" hint="What this part of the app is about, such as Orders" value="" isLocked={isLocked} isFirst onSave={(name) => { setIsNaming(false); onRow(name); }} />;
  return (
    <label className="field">Row on the map
      <select disabled={isLocked} value={row} onChange={({ target }) => { if (target.value) onRow(target.value); else setIsNaming(true); }}>
        {rows.map((name) => <option key={name}>{name}</option>)}
        <option value="">A new row…</option>
      </select>
    </label>
  );
}

export function BlockPanel({ feature, block, graph, today, sketch, isLocked, rows, isJustAdded, onDesign, onSelect, onDrawing }: {
  feature: Feature; block: DesignBlock; graph: Graph; /** The row of each block. */ rows: ReadonlyMap<string, string>; isJustAdded: boolean; today: Drawn | undefined; sketch: Sketch | undefined; isLocked: boolean;
  onDesign: (design: Design) => void; onSelect: (id: string | undefined) => void; onDrawing: () => void;
}) {
  const { design } = feature;
  const id = idOf(block);
  const isNew = !graph.nodes.some((node) => node.id === id);
  const kind = block.kind as DrawnKind;
  const save = (change: Partial<DesignBlock>) => {
    onDesign(editBlock(design, id, change));
    if (change.label) onSelect(idOf({ ...block, ...change }));
  };
  const field = { isLocked };
  return (
    <>
      <p className="kind" data-kind={kind}>{isNew ? "new" : "change"} {kind}</p>
      {isNew
        ? <Field {...field} isFirst={isJustAdded} label="Name" hint={`${NAMES[kind].hint}, such as ${NAMES[kind].example}`} value={block.label} check={(name) => nameProblem(design, graph, id, name)} onSave={(label) => save({ label })} />
        : <h2>{block.label}</h2>}
      {(kind === "page" || kind === "component") && <Look {...{ feature, block, sketch, isLocked, onDrawing }} today={isNew ? undefined : today} />}
      <Field {...field} label={isNew ? "What it does" : "What has to change"} rows={3} value={block.purpose} onSave={(purpose) => save({ purpose })} />
      <details><summary>More for the agents</summary>
      <Field {...field} label="What goes in" rows={2} value={block.inputs} onSave={(inputs) => save({ inputs })} />
      <Field {...field} label="What comes out" rows={2} value={block.outputs} onSave={(outputs) => save({ outputs })} />
      <Field {...field} label="Rules" hint="One per line" rows={4} value={block.rules.join("\n")} onSave={(text) => save({ rules: lines(text) })} />
      <Field {...field} label="Done when" hint="One per line. Agents have to prove each one" rows={4} value={block.acceptance.join("\n")} onSave={(text) => save({ acceptance: lines(text) })} />
      <Field {...field} label="Always true" hint="One per line, for any input. A prover checks each one, so only about logic such as money, limits or dates" rows={3} value={(block.promises ?? []).join("\n")} onSave={(text) => save({ promises: lines(text) })} />
      </details>
      {isNew && <Row row={rows.get(id) ?? ""} rows={[...new Set(rows.values())].sort()} isLocked={isLocked} onRow={(flow) => save({ flow })} />}
      <Links id={id} design={design} graph={graph} isLocked={isLocked} onDesign={onDesign} />
      {!isLocked && <p><button className="action" onClick={() => { onDesign(removeBlock(design, graph, id)); onSelect(undefined); }}>{isNew ? "Delete this block" : "Leave this block as it is"}</button></p>}
    </>
  );
}
