import { type FormEvent, useMemo, useState } from "react";
import { draw, type Graph, type Run, startRun } from "./api";
import { FocusBar, useFocus } from "./Focus";
import { DesignCanvas } from "./DesignCanvas";
import {
  connect, fromDesign, merge, named, type Draft, type DraftBlock, EMPTY, linkKinds, NAMES, problems, removeBlock, sameLink, toDesign, useDraft,
} from "./draft";
import { Prose } from "./Prose";
import { linkId, type Selection } from "./selection";
import { useSimplified } from "./Simplified";

const MODELS = ["opus", "sonnet", "haiku"];
type Change = (change: (draft: Draft) => Draft) => void;

function Field({ label, hint, value, onChange, rows }: {
  label: string; hint?: string; value: string; onChange: (value: string) => void; rows?: number;
}) {
  return (
    <label className="field">
      {label}{hint && <small>{hint}</small>}
      {rows ? <textarea rows={rows} value={value} onChange={(event) => onChange(event.target.value)} />
        : <input value={value} onChange={(event) => onChange(event.target.value)} />}
    </label>
  );
}

/** Every link that touches `id`, drawn or existing, and a way to add one without dragging. */
function Links({ id, draft, graph, onDraft }: { id: string; draft: Draft; graph: Graph; onDraft: Change }) {
  const blocks = [
    ...draft.blocks.filter((block) => block.isNew).map(({ key, kind, label }) => ({ id: key, kind, label: label || `New ${kind}` })),
    ...graph.nodes,
  ];
  const name = (id: string) => blocks.find((block) => block.id === id)?.label ?? id;
  const kind = blocks.find((block) => block.id === id)?.kind;
  if (!kind) return null;
  const targets = blocks.filter((other) => other.id !== id && linkKinds(kind, other.kind).length + linkKinds(other.kind, kind).length > 0);
  const drawn = draft.links.filter((link) => link.from === id || link.to === id);
  return (
    <>
      <h3>New links</h3>
      <ul>{drawn.map((link) => (
        <li key={linkId(link)} className="row">
          <span>{name(link.from)} <em>{link.kind}</em> {name(link.to)}</span>
          <button className="action" onClick={() => onDraft((draft) => ({ ...draft, links: draft.links.filter((other) => !sameLink(other, link)) }))}>
            Remove
          </button>
        </li>
      ))}</ul>
      <label className="field">
        Connect to
        <select value="" onChange={(event) => onDraft((draft) => connect(draft, graph, id, event.target.value))}>
          <option value="">Choose a block</option>
          {targets.map((other) => <option key={other.id} value={other.id}>{other.kind}: {other.label}</option>)}
        </select>
      </label>
    </>
  );
}

function BlockForm({ block, draft, graph, onDraft, onClose }: {
  block: DraftBlock; draft: Draft; graph: Graph; onDraft: Change; onClose: () => void;
}) {
  const set = (field: Partial<DraftBlock>) => onDraft((draft) => ({
    ...draft, blocks: draft.blocks.map((other) => (other.key === block.key ? { ...other, ...field } : other)),
  }));
  const { hint, example } = NAMES[block.kind];
  return (
    <>
      <p className="kind" data-kind={block.kind}>{block.isNew ? "new" : "change"} {block.kind}</p>
      {block.isNew
        ? <Field label="Name" hint={`${hint}, such as ${example}`} value={block.label} onChange={(label) => set({ label })} />
        : <h2>{block.label}</h2>}
      <Field label={block.isNew ? "What it does" : "What has to change"} rows={3} value={block.purpose} onChange={(purpose) => set({ purpose })} />
      <Field label="What goes in" hint="Fields, parameters or where the data comes from" rows={2} value={block.inputs} onChange={(inputs) => set({ inputs })} />
      <Field label="What comes out" hint="An example is best" rows={2} value={block.outputs} onChange={(outputs) => set({ outputs })} />
      <Field label="Rules" hint="One per line" rows={3} value={block.rules} onChange={(rules) => set({ rules })} />
      <Field label="Done when" hint="One per line. Agents have to prove each one" rows={3} value={block.acceptance} onChange={(acceptance) => set({ acceptance })} />
      <Links id={block.key} draft={draft} graph={graph} onDraft={onDraft} />
      <p>
        <button className="action" onClick={() => { onDraft((draft) => removeBlock(draft, block.key)); onClose(); }}>
          {block.isNew ? "Delete this block" : "Leave this block as it is"}
        </button>
      </p>
    </>
  );
}

function Selected({ selection, draft, graph, onDraft, onClose }: {
  selection: Selection; draft: Draft; graph: Graph; onDraft: Change; onClose: () => void;
}) {
  if (selection.type === "file") return null;
  if (selection.type === "link") {
    const link = draft.links.find((link) => linkId(link) === selection.id);
    if (!link) return <p>This link already exists in the code.</p>;
    const kindOf = (id: string) => draft.blocks.find((block) => block.key === id)?.kind ?? graph.nodes.find((node) => node.id === id)?.kind;
    const [from, to] = [kindOf(link.from), kindOf(link.to)];
    const kinds = from && to ? linkKinds(from, to) : [];
    const has = (kind: typeof link.kind) => draft.links.some((other) => sameLink(other, { ...link, kind }));
    const toggle = (kind: typeof link.kind) => onDraft((draft) => ({
      ...draft,
      links: has(kind) ? draft.links.filter((other) => !sameLink(other, { ...link, kind })) : [...draft.links, { ...link, kind }],
    }));
    return (
      <>
        <h2>New link</h2>
        {kinds.length > 1 ? kinds.map((kind) => (
          <label key={kind} className="check"><input type="checkbox" checked={has(kind)} onChange={() => toggle(kind)} /> {kind}</label>
        )) : <p>{link.kind}</p>}
        <p><button className="action" onClick={() => {
          onDraft((draft) => ({ ...draft, links: draft.links.filter((other) => other.from !== link.from || other.to !== link.to) }));
          onClose();
        }}>Delete this link</button></p>
      </>
    );
  }
  const block = draft.blocks.find((block) => block.key === selection.id);
  if (block) return <BlockForm key={block.key} {...{ block, draft, graph, onDraft, onClose }} />;
  const node = graph.nodes.find((node) => node.id === selection.id);
  if (!node || node.kind === "module") return <p>This block is not in the graph any more.</p>;
  const { id, kind, label } = node;
  return (
    <>
      <p className="kind" data-kind={kind}>existing {kind}</p>
      <h2>{label}</h2>
      <button className="action" onClick={() => onDraft((draft) => ({
        ...draft,
        blocks: [...draft.blocks, { key: id, isNew: false, kind, label, purpose: "", inputs: "", outputs: "", rules: "", acceptance: "", x: 0, y: 0 }],
      }))}>Change this block</button>
      <Links id={id} draft={draft} graph={graph} onDraft={onDraft} />
    </>
  );
}

/** Describe the feature, and Claude draws it. The user can still change everything. */
function Describe({ draft, graph, model, onDraft }: { draft: Draft; graph: Graph; model: string; onDraft: Change }) {
  const [text, setText] = useState("");
  const [message, setMessage] = useState<{ isError: boolean; text: string }>();
  const [isDrawing, setIsDrawing] = useState(false);
  const questions = draft.questions ?? [];
  const hasDrawn = draft.blocks.length + draft.links.length > 0;

  function start(event: FormEvent) {
    event.preventDefault();
    setIsDrawing(true);
    setMessage(undefined);
    const sent = named(draft);
    draw(text, sent.blocks.length + sent.links.length > 0 ? toDesign(sent) : null, model || null).then(
      ({ design, questions, cost_usd }) => {
        onDraft((now) => ({ ...merge(fromDesign(design, graph, sent), sent, now), questions }));
        setText("");
        setMessage({ isError: false, text: `Drawn for $${cost_usd.toFixed(2)}. Click a block to check or change it.` });
      },
      (reason: Error) => setMessage({ isError: true, text: reason.message }),
    ).finally(() => setIsDrawing(false));
  }

  return (
    <form onSubmit={start}>
      <Field
        label={hasDrawn ? "Change the drawing" : "Describe it, and Claude draws it"} rows={4} value={text} onChange={setText}
        hint={hasDrawn ? "What should be different" : "Or add blocks yourself with the buttons above the graph"}
      />
      <button className="action" disabled={isDrawing || !text.trim()}>{isDrawing ? "Reading the code and drawing…" : "Draw it"}</button>
      {message && <p role={message.isError ? "alert" : "status"}>{message.text}</p>}
      {questions.length > 0 && <>
        <h3>Please check</h3>
        <ul className="todo">{questions.map((question) => <li key={question}><Prose text={question} /></li>)}</ul>
      </>}
    </form>
  );
}

function BuildForm({ draft, graph, onDraft, onStarted }: {
  draft: Draft; graph: Graph; onDraft: Change; onStarted: (run: Run) => void;
}) {
  const [model, setModel] = useState("");
  const [isReviewed, setIsReviewed] = useState(true);
  const [isTeam, setIsTeam] = useState(false);
  const [budget, setBudget] = useState("30");
  const [error, setError] = useState<string>();
  const [isStarting, setIsStarting] = useState(false);
  const isSeen = ({ kind }: DraftBlock) => kind === "page" || kind === "component";
  const hasSides = draft.blocks.some(isSeen) && !draft.blocks.every(isSeen);
  const missing = problems(draft, graph);
  if (!(Number(budget) > 0)) missing.push("The spending limit has to be above zero.");

  function build(event: FormEvent) {
    event.preventDefault();
    setIsStarting(true);
    setError(undefined);
    startRun(toDesign(draft), { model: model || null, budget_usd: Number(budget), team: isTeam && hasSides, review: isReviewed }).then(
      (run) => { onDraft(() => EMPTY); onStarted(run); },
      (reason: Error) => { setError(reason.message); setIsStarting(false); },
    );
  }

  return (
    <>
    <h2>Design a feature</h2>
    <Describe draft={draft} graph={graph} model={model} onDraft={onDraft} />
    <form onSubmit={build}>
      <h3>The feature</h3>
      <Field label="Name" value={draft.title} onChange={(title) => onDraft((draft) => ({ ...draft, title }))} />
      <Field label="Goal" hint="Who needs it, and what they can do with it" rows={4} value={draft.goal} onChange={(goal) => onDraft((draft) => ({ ...draft, goal }))} />
      <h3>Agents</h3>
      <label className="field">Model
        <select value={model} onChange={(event) => setModel(event.target.value)}>
          <option value="">Your account's default</option>
          {MODELS.map((model) => <option key={model}>{model}</option>)}
        </select>
      </label>
      {hasSides && (
        <label className="check">
          <input type="checkbox" checked={isTeam} onChange={() => setIsTeam(!isTeam)} /> Work as a team: a lead, one agent for the pages and one for the server
        </label>
      )}
      <label className="check">
        <input type="checkbox" checked={isReviewed} onChange={() => setIsReviewed(!isReviewed)} /> Let another agent review the finished code
      </label>
      <Field label="Spending limit in dollars" hint="For each instruction you give" value={budget} onChange={setBudget} />
      {missing.length > 0 && <><h3>Before agents can start</h3><ul className="todo">{missing.map((text) => <li key={text}>{text}</li>)}</ul></>}
      {error && <p role="alert">{error}</p>}
      <p className="row">
        <button className="action primary" disabled={missing.length > 0 || isStarting}>{isStarting ? "Starting…" : "Build it"}</button>
        <button type="button" className="action" onClick={() => { if (window.confirm("Clear the whole design?")) onDraft(() => EMPTY); }}>Clear</button>
      </p>
    </form>
    </>
  );
}

export function DesignView({ repo, graph: whole, onStarted }: { repo: string; graph: Graph; onStarted: (run: Run) => void }) {
  const [draft, setDraft] = useDraft(repo);
  const [selection, setSelection] = useState<Selection>();
  const existing = useMemo(() => new Set(whole.nodes.map((node) => node.id)), [whole]);
  const used = [...draft.blocks.map((block) => block.key), ...draft.links.flatMap((link) => [link.from, link.to])].filter((id) => existing.has(id));
  const { graph, notice } = useSimplified(whole, used);
  const [kept, setKept] = useState(used);
  const view = useFocus(graph, kept);
  // Blocks only move when something would otherwise be missing.
  if (used.some((id) => !view.shown.nodes.some((node) => node.id === id)) && used.join() !== kept.join()) setKept(used);
  const close = () => setSelection(undefined);
  return (
    <main>
      <section aria-label="Design">
        <DesignCanvas
          search={<><FocusBar graph={graph} view={view} onFocus={(id) => setSelection({ type: "node", id })} />{notice}</>}
          graph={view.shown} draft={draft} onDraft={setDraft} selection={selection} onSelect={setSelection} />
      </section>
      {/* Hidden rather than removed, because Claude can be drawing while the user looks at a block. */}
      <aside hidden={selection !== undefined}>
        <BuildForm draft={draft} graph={whole} onDraft={setDraft} onStarted={onStarted} />
      </aside>
      {selection && (
        <aside>
          <button className="action" onClick={close}>Back to the feature</button>
          <Selected {...{ selection, draft }} graph={whole} onDraft={setDraft} onClose={close} />
        </aside>
      )}
    </main>
  );
}
