import { momentOf } from "../tasks";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  buildFeature, createFeature, createTickets, deleteFeature, type Design, type Feature, type Graph, pauseFeature, resumeFeature, type Run, say, saveDesign, stopThinking, unplanFeature,
} from "../api";
import { Details } from "../Details";
import { Find } from "../Find";
import { Icon } from "../Icons";
import { Scene } from "../Scene";
import { useGallery } from "../gallery";
import { useLivePages } from "../live";
import { startRepoPreview } from "../api";
import { MapCanvas } from "../MapCanvas";
import { ModeSwitch } from "../ModeSwitch";
import { go } from "../route";
import type { Selection } from "../selection";
import { useSimplified } from "../Simplified";
import { BlockPanel, Field, Links } from "./BlockPanel";
import { Composer, type Place, Transcript } from "./Chat";
import { type FeatureStore, isDrawing, useSketches } from "./features";
import { flows } from "../flows";
import { estimate } from "./estimate";
import { addBlock, changeBlock, connect, differs, type DrawnKind, idOf, KINDS, planned, refusal, removeBlock, usualRow } from "./model";
import { Board, NEW_TICKET, TicketPanel } from "./Tickets";

const STAGES: Record<Feature["stage"]["name"], string> = { designing: "Being designed", planned: "Its tickets are ready", building: "Being built, or done" };
const NO_DESIGN: Design = { title: "", goal: "", blocks: [], links: [] };
/** Until Claude names a feature, it is called by the first words of what the user asked. */
const shorten = (text: string) => (text.length <= 40 ? text : `${text.slice(0, 40).replace(/\s+\S*$/, "")}…`);
const titleOf = (feature: Feature) => feature.design.title || shorten(feature.chat[0]?.text ?? "") || "New feature";

function Head({ feature, onDesign, isLocked, onChange, onDeleted, onAddTicket, isBoard, onBoard }: {
  feature: Feature; onDesign: (design: Design) => void; isLocked: boolean; onChange: (feature: Feature) => void; onDeleted: () => void; onAddTicket: () => void; isBoard: boolean; onBoard: (isBoard: boolean) => void;
}) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const act = (work: Promise<Feature>) => {
    setIsBusy(true);
    setError(undefined);
    work.then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };
  const { stage, design, tickets, progress } = feature;
  const limit = tickets.reduce((sum, ticket) => sum + ticket.budget_usd, 0);
  const isWaiting = isBusy || feature.busy !== null;
  const done = progress.filter(({ status }) => status === "done").length;
  const remove = () => {
    if (!window.confirm(stage.name === "building" ? "Delete this feature, its tickets and everything the agents built for it?" : "Delete this design?")) return;
    deleteFeature(feature.id).then(onDeleted, (reason: Error) => setError(reason.message));
  };
  return (
    <div className="head">
      <h2>{titleOf(feature)}</h2>
      {design.goal && <p>{design.goal}</p>}
      {stage.name === "planned" && <>
        <p>{tickets.length === 1 ? "One ticket" : `${tickets.length} tickets`}. Click one to read or change it before the agents start.</p>
        <p className="row left">
          <button className="action" onClick={onAddTicket}>Add a ticket</button>
          <button className="action" disabled={isWaiting} onClick={() => { if (window.confirm("Change the design again? These tickets are thrown away, and Claude writes new ones from the changed design.")) act(unplanFeature(feature.id)); }}>Change the design again</button>
        </p>
      </>}
      {stage.name === "building" && <>
        <p role="status">
          {stage.whole ? "All tickets are done and joined. Open the whole feature to see how it was tested, and to review it." : `${done} of ${tickets.length} tickets done.`}
          {" "}${feature.spent_usd.toFixed(2)} spent of at most ${limit + 30}.
        </p>
        <p className="row left">
          {!stage.whole && (stage.paused
            ? <button className="action primary" disabled={isBusy} onClick={() => act(resumeFeature(feature.id, null))}>Resume all</button>
            : <button className="action" disabled={isBusy} onClick={() => act(pauseFeature(feature.id, null))}>Pause all</button>)}
          {!stage.whole && <button className="action" onClick={onAddTicket}>Add a ticket</button>}
        </p>
      </>}
      {stage.name !== "designing" && (
        <p className="switch" role="group" aria-label="Show the tickets">
          <button aria-pressed={isBoard} onClick={() => onBoard(true)}>In order</button><button aria-pressed={!isBoard} onClick={() => onBoard(false)}>On the map</button>
        </p>
      )}
      {stage.name === "building" && feature.problem && <p role="alert">{feature.problem}</p>}
      {error && <p role="alert">{error}</p>}
      {stage.name === "designing" && design.blocks.length > 0 && (
        <details open={!design.title}><summary>Name and goal</summary>
          <Field key={`name ${design.title}`} label="Name" value={design.title} isLocked={isLocked} onSave={(title) => onDesign({ ...design, title })} />
          <Field key={`goal ${design.goal}`} label="Goal" hint="Who needs it, and what they can do with it" rows={3} value={design.goal} isLocked={isLocked} onSave={(goal) => onDesign({ ...design, goal })} />
        </details>
      )}
      {feature.cost_usd > 0 && <p><small className="quiet">Designing it has cost ${feature.cost_usd.toFixed(2)} so far.</small></p>}
      <details><summary>More</summary><p><button className="action" onClick={remove}>Delete this feature</button></p></details>
    </div>
  );
}

/** Where the feature is on its way, and the one thing to do next. It stays in view. */
function Steps({ feature, runs, onChange }: { feature: Feature; runs: Run[]; onChange: (feature: Feature) => void }) {
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  const act = (work: Promise<Feature>) => {
    setIsBusy(true);
    setError(undefined);
    work.then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };
  const { stage, design, tickets, progress, busy } = feature;
  const limit = tickets.reduce((sum, { budget_usd }) => sum + budget_usd, 0);
  const whole = stage.name === "building" ? stage.whole : undefined;
  const at = stage.name === "designing" ? (busy === "splitting" ? 1 : 0) : stage.name === "planned" ? 1 : whole ? 3 : 2;
  const drawing = Object.values(feature.mockups).filter(({ name }) => name === "drawing").length;
  const done = progress.filter(({ status }) => status === "done").length;
  // Joining and testing everything is one more task.
  const likely = estimate(runs, tickets.length + 1);
  const stop = <button key="stop" className="action" disabled={isBusy} onClick={() => act(stopThinking(feature.id))}>Stop</button>;
  const [note, button] = stage.name === "designing"
    ? busy === "splitting" ? ["Claude writes the tickets. This takes a minute or two.", stop]
      : busy ? ["Claude is reading the code and drawing.", stop]
      : design.blocks.length === 0 ? ["Say what you want on the right.", null]
      : drawing > 0 ? [`Claude is drawing ${drawing === 1 ? "one screen" : `${drawing} screens`}. Then you can go on.`, null]
      : !design.title ? ["Give the feature a name on the right, then go on.", null]
      : ["Happy with it? Claude splits it into tickets, for up to $3.", <button key="tickets" className="action primary" disabled={isBusy} onClick={() => act(createTickets(feature.id))}>Create tickets</button>]
    : stage.name === "planned" ? [`${likely ? `Probably ${likely}, going by earlier tasks in this project. ` : ""}They stop at $${limit + 30} at the latest.`, <button key="start" className="action primary" disabled={isBusy || busy !== null} onClick={() => act(buildFeature(feature.id))}><Icon name="sparkle" />Start the agents</button>]
    : whole ? ["All tickets are done and joined.", <button key="open" className="action primary" onClick={() => go({ type: "run", id: whole })}><Icon name="review" />Review the feature</button>]
    : [`${done} of ${tickets.length} tickets done, $${feature.spent_usd.toFixed(2)} spent.`, null] as const;
  return (
    <div className="stages">
      <ol>{["Design", "Tickets", "Build", "Review"].map((name, index) => <li key={name} aria-current={index === at ? "step" : undefined} data-done={index < at}><i>{index < at ? <Icon name="done" /> : index + 1}</i>{name}</li>)}</ol>
      <p role={error ? "alert" : "status"}>{error ?? note}</p>
      {button}
    </div>
  );
}

export function DesignView({ graph: whole, runs, store, id }: { graph: Graph; runs: Run[]; store: FeatureStore; id: string | undefined }) {
  const feature = store.features?.find((feature) => feature.id === id);
  const [selection, setSelection] = useState<Selection>();
  const [place, setPlace] = useState<Place>();
  const [ticket, setTicket] = useState<number>();
  const [isBoard, setIsBoard] = useState(false);
  const [target, setTarget] = useState<{ ids: string[]; count: number }>();
  const [error, setError] = useState<string>();
  /** Why something the user tried did not happen. */
  const [hint, setHint] = useState<string>();
  /** What Claude changed in its last answer. */
  const [fresh, setFresh] = useState<ReadonlySet<string>>(new Set());
  /** The block that the user has just added. Its name comes next. */
  const [added, setAdded] = useState<string>();
  const { drawn } = useGallery();
  const live = useLivePages(startRepoPreview, true);
  const sketches = useSketches(feature);
  // Shown at once, before the server has saved it.
  const [mine, setMine] = useState<Design>();
  const design = mine ?? feature?.design ?? NO_DESIGN;
  const isLocked = feature !== undefined && (feature.stage.name !== "designing" || feature.busy !== null);

  const used = design.blocks.map(idOf).concat(design.links.flatMap((link) => [link.from, link.to]));
  const { graph: useful, notice } = useSimplified(whole, used);
  const key = JSON.stringify(design);
  const [isAlone, setIsAlone] = useState(true);
  const inApp = useMemo(() => planned(useful, design), [useful, key]);
  const rows = useMemo(() => flows(inApp), [inApp]);
  // The rest of the app hides a small feature. Its own blocks, and what they work with, are what it is about.
  const graph = useMemo(() => {
    if (!isAlone || design.blocks.length === 0) return inApp;
    const own = new Set(used);
    return { ...inApp, nodes: inApp.nodes.filter(({ id }) => own.has(id)), links: inApp.links.filter(({ from, to }) => own.has(from) && own.has(to)) };
  }, [inApp, isAlone]);
  const goTo = (ids: string[]) => setTarget((old) => ({ ids, count: (old?.count ?? 0) + 1 }));

  // A feature that starts with what the user just did keeps what is selected.
  const started = useRef<string>(undefined);
  useEffect(() => {
    if (id !== undefined && id === started.current) return;
    started.current = undefined;
    setSelection(undefined); setPlace(undefined); setTicket(undefined); setMine(undefined); setIsBoard(false); setHint(undefined); setFresh(new Set()); setAdded(undefined);
  }, [id]);
  // Another design is open, or Claude has drawn: show where it is.
  const blocks = (feature?.design.blocks ?? []).map(idOf).join("\n");
  const isThinking = feature?.busy === "thinking";
  /** The design that Claude began with, while it thinks. */
  const thinkingAbout = useRef<{ id: string; design: Design }>(undefined);
  useEffect(() => {
    if (isThinking) { if (feature) thinkingAbout.current ??= { id: feature.id, design: feature.design }; return; }
    const before = thinkingAbout.current;
    thinkingAbout.current = undefined;
    const changed = before && feature?.id === before.id && before.design.blocks.length > 0 ? differs(before.design, feature.design) : [];
    if (before) setFresh(new Set(changed));
    if (blocks && (before || !target)) goTo(changed.length > 0 ? changed : blocks.split("\n"));
  }, [blocks, isThinking]);

  /** Everything the user does starts a feature when none is open. */
  const open = async (): Promise<string> => {
    // Right after the first change, the page does not know the new feature yet.
    const known = feature?.id ?? started.current;
    if (known) return known;
    const created = await createFeature();
    started.current = created.id;
    store.replace(created);
    go({ type: "design", id: created.id });
    return created.id;
  };
  const saving = useRef(Promise.resolve());
  const past = useRef<Design[]>([]);
  const undone = useRef<Design[]>([]);
  useEffect(() => { past.current = []; undone.current = []; }, [id]);
  const undo = () => { const last = past.current.pop(); if (last) { undone.current.push(design); setSelection(undefined); save(last, true); } };
  const redo = () => { const next = undone.current.pop(); if (next) { past.current.push(design); setSelection(undefined); save(next, true); } };
  function save(next: Design, isUndo = false) {
    if (!isUndo) { past.current = [...past.current.slice(-49), design]; undone.current = []; }
    setHint(undefined);
    setMine(next);
    setError(undefined);
    saving.current = saving.current.then(async () => {
      try {
        store.replace(await saveDesign(await open(), next));
      } catch (reason) {
        setError((reason as Error).message);
      }
      setMine((now) => (now === next ? undefined : now));
    });
  }

  function add(kind: DrawnKind) {
    // It belongs to what the user looks at, or else to where the rest of the feature is.
    const at = place?.id.startsWith("cell:") || place?.id.startsWith("row:") ? place.id.split(":")[1] : selection?.type === "node" ? rows.get(selection.id) : undefined;
    const added = addBlock(design, whole, kind, at ?? usualRow(rows, design.blocks.map(idOf)));
    save(added.design);
    setAdded(added.id);
    setSelection({ type: "node", id: added.id });
    goTo([added.id]);
  }

  const block = selection?.type === "node" ? design.blocks.find((block) => idOf(block) === selection.id) : undefined;
  const node = selection?.type === "node" ? whole.nodes.find((node) => node.id === selection.id) : undefined;
  const chosen = feature?.tickets.find(({ number }) => number === ticket) ?? (ticket === 0 ? NEW_TICKET : undefined);
  const about: Place | undefined = selection?.type === "node" && (block || node) ? { id: selection.id, name: selection.id.replace(":", " ") } : place;
  const tickets = useMemo(() => new Map((feature?.tickets ?? []).flatMap((ticket, index) => {
    const status = feature?.progress[index]?.status ?? "to-do";
    return ticket.blocks.map((block) => [block, { number: ticket.number, status }] as const);
  })), [feature]);
  const drawing = useMemo(() => new Set(Object.entries(feature?.mockups ?? {}).filter(([, mockup]) => mockup.name === "drawing").map(([id]) => id)), [feature]);
  const clear = () => { setSelection(undefined); setPlace(undefined); setTicket(undefined); setHint(undefined); setAdded(undefined); };
  const showBlock = (id: string) => { setIsBoard(false); setTicket(undefined); setSelection({ type: "node", id }); goTo([id]); };

  const keys = useRef<(event: KeyboardEvent) => void>(undefined);
  keys.current = (event) => {
    if (isLocked || (event.target instanceof HTMLElement && event.target.closest("input, textarea, select, dialog"))) return;
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") { event.preventDefault(); if (event.shiftKey) redo(); else undo(); }
    if (event.ctrlKey && event.key === "y") { event.preventDefault(); redo(); }
    if ((event.key === "Delete" || event.key === "Backspace") && block) { event.preventDefault(); save(removeBlock(design, whole, idOf(block))); setSelection(undefined); }
  };
  useEffect(() => {
    const press = (event: KeyboardEvent) => keys.current?.(event);
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  }, []);
  const unfinished = (store.features ?? []).filter(({ stage }) => stage.name !== "building").slice(0, 3);
  const older = (store.features ?? []).filter((feature) => !unfinished.includes(feature));
  // Tickets are read in the order in which they are built.
  const stage = feature?.stage.name;
  useEffect(() => { if (stage === "planned") setIsBoard(true); }, [stage, id]);

  return (
    <main>
      <section className="framed designing" aria-label="Design on the map">
        {feature && <Steps feature={{ ...feature, design }} runs={runs} onChange={store.replace} />}
        <div className="bar">
          <ModeSwitch mode="design" />
          <select aria-label="Feature" value={feature?.id ?? ""} onChange={(event) => go({ type: "design", id: event.target.value || undefined })}>
            <option value="">New feature</option>
            {store.features?.map((feature) => <option key={feature.id} value={feature.id}>{titleOf(feature)}</option>)}
          </select>
          {!isLocked && <span className="add" role="toolbar" aria-label="Add a block">Add {KINDS.map((kind) => <button key={kind} className="action" data-kind={kind} title={place ? `Adds it to ${place.name}` : selection ? "Adds it next to what you chose" : "Adds it to the row of this feature. Click another row or box first to add it there"} onClick={() => add(kind)}>{kind}</button>)}</span>}
          {!isLocked && past.current.length > 0 && <button className="action" title="Take back the last change (Ctrl+Z)" onClick={undo}>Undo</button>}
          {!isLocked && undone.current.length > 0 && <button className="action" title="Do it again (Ctrl+Shift+Z)" onClick={redo}>Redo</button>}
          {!isBoard && design.blocks.length > 0 && <span className="switch" role="group" aria-label="What the map shows">
            <button aria-pressed={isAlone} onClick={() => { setIsAlone(true); goTo(used); }}>This feature</button><button aria-pressed={!isAlone} onClick={() => { setIsAlone(false); goTo(used); }}>In the whole app</button>
          </span>}
          {!isBoard && (!isAlone || design.blocks.length === 0) && <><Find graph={graph} onChoose={showBlock} />{notice}</>}
          {(error || store.error) && <p role="alert">{error ?? store.error}</p>}
          {hint && <p role="status" className="hint">{hint}</p>}
        </div>
        {isBoard && feature
          ? <Board feature={feature} chosen={ticket} onChoose={(number) => { setSelection(undefined); setTicket(number); }} />
          : <MapCanvas
              graph={graph} drawn={drawn} live={live} selection={selection} target={target}
              onSelect={(selection) => { clear(); if (selection?.type === "node" && tickets.has(selection.id) && feature?.stage.name !== "designing") setTicket(tickets.get(selection.id)?.number); else setSelection(selection); }}
              design={{ sketches, drawing, tickets, place: place?.id, fresh, drawing_of: `${feature?.id} ${isAlone}`, onPlace: (place) => { clear(); setPlace(place); }, onConnect: isLocked ? undefined : (a, b) => {
                const next = connect(design, whole, a, b);
                if (next !== design) save(next); else if (a !== b) setHint(refusal(a, b));
              } }}
            />}
      </section>
      <aside className="design">
        <div className="scroll">
          {(selection || chosen) && <button className="action" onClick={clear}>Back to the feature</button>}
          {feature && chosen && <TicketPanel key={`${feature.id} ${chosen.number}`} feature={feature} ticket={chosen} onChange={store.replace} onBlock={(id) => { setIsBoard(false); setTicket(undefined); setSelection({ type: "node", id }); goTo([id]); }} onClose={clear} />}
          {!chosen && block && feature && (
            <BlockPanel
              key={idOf(block)} feature={{ ...feature, design }} block={block} graph={whole} today={drawn.get(idOf(block))} sketch={sketches.get(idOf(block))} isLocked={isLocked} rows={rows} isJustAdded={added === idOf(block)}
              onDesign={save} onSelect={(id) => setSelection(id ? { type: "node", id } : undefined)} onDrawing={() => { void store.refresh(feature.id); }}
            />
          )}
          {!chosen && !block && selection?.type === "node" && node && <>
            {!isLocked && <p><button className="action primary" onClick={() => save(changeBlock(design, node))}>Change this block</button></p>}
            <Details selection={selection} graph={whole} code={{ type: "repo" }} onSelect={setSelection}
              picture={drawn.has(node.id) && <img className="drawn" src={drawn.get(node.id)?.url} alt="What it looks like in the app" />} />
            <Links id={node.id} design={design} graph={whole} isLocked={isLocked} onDesign={save} />
          </>}
          {!chosen && selection?.type === "link" && (whole.links.some((link) => `${link.from} ${link.kind} ${link.to}` === selection.id)
            ? <Details selection={selection} graph={whole} code={{ type: "repo" }} onSelect={setSelection} />
            : <p>This link is part of the design. Open one of its blocks to remove it.</p>)}
          {!chosen && !selection && (feature ? <>
            <Head feature={{ ...feature, design }} onDesign={save} isLocked={isLocked} onChange={store.replace} isBoard={isBoard} onBoard={setIsBoard} onAddTicket={() => setTicket(0)} onDeleted={() => { store.remove(feature.id); go({ type: "design", id: undefined }); }} />
            {fresh.size > 0 && feature.stage.name === "designing" && (
              <div className="panel-offer">
                <p><b>{fresh.size === 1 ? "Claude changed one block" : `Claude changed ${fresh.size} blocks`}</b></p>
                <ul>{[...fresh].map((id) => <li key={id}><button onClick={() => showBlock(id)}><i className="glyph" data-kind={id.slice(0, id.indexOf(":"))} />{id.slice(id.indexOf(":") + 1)}</button></li>)}</ul>
                <p><button className="action" onClick={() => setFresh(new Set())}>Got it</button></p>
              </div>
            )}
            <Transcript feature={feature} onChange={store.replace} />
          </> : <>
            {unfinished.length > 0 && <><h2>Go on with your design</h2><div className="offers">{unfinished.map((feature) => (
              <button key={feature.id} className="offer" onClick={() => go({ type: "design", id: feature.id })}><Icon name="changed" /><span><b>{titleOf(feature)}</b><small>{STAGES[feature.stage.name]}, started {momentOf(feature.created_at)}</small></span><Icon name="next" /></button>
            ))}</div></>}
            <Scene name="design" />
            <h2>Draw what you want, then let agents build it</h2>
            <ol className="howto">
              <li>Say it below in your own words. Claude reads your code and asks what it needs to know.</li>
              <li>It draws the feature here, with its screens. Change what you like, or add blocks yourself.</li>
              <li>It becomes tickets. A team of agents builds them, and you see the price before they start.</li>
            </ol>
            <p className="quiet">About one part of the app? Click a box or the name of a row first. The map finds the place for each block by itself.</p>
            {older.length > 0 && <><h3>Your other features</h3><ul>{older.map((feature) => (
              <li key={feature.id}><button onClick={() => go({ type: "design", id: feature.id })}>{titleOf(feature)}<small className="quiet">{STAGES[feature.stage.name]}, started {momentOf(feature.created_at)}</small></button></li>
            ))}</ul></>}
          </>)}
        </div>
        {!chosen && (!feature || feature.stage.name === "designing") && (
          <Composer
            label="What you want" price="Up to $3, and each screen it draws up to $2" about={about} isBusy={isLocked} onClear={() => { setSelection(undefined); setPlace(undefined); }}
            placeholder={about ? `What should change here?` : feature?.chat.at(-1)?.questions.length ? "Or say it in your own words" : design.blocks.length > 0 ? "What should be different?" : "Describe the feature"}
            onSend={async (text) => {
              await saving.current;
              const id = await open();
              store.replace(await say(id, text, about?.name ?? null));
              setSelection(undefined);
            }}
          />
        )}
      </aside>
    </main>
  );
}
