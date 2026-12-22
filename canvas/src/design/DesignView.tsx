import { useEffect, useMemo, useRef, useState } from "react";
import {
  buildFeature, createFeature, createTickets, deleteFeature, type Design, type Feature, type Graph, pauseFeature, resumeFeature, say, saveDesign, unplanFeature,
} from "../api";
import { Details } from "../Details";
import { Find } from "../Focus";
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
import { addBlock, changeBlock, connect, type DrawnKind, idOf, KINDS, planned } from "./model";
import { Board, NEW_TICKET, TicketPanel } from "./Tickets";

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
  const drawing = isDrawing(feature);
  const remove = () => {
    if (!window.confirm(stage.name === "building" ? "Delete this feature, its tickets and everything the agents built for it?" : "Delete this design?")) return;
    deleteFeature(feature.id).then(onDeleted, (reason: Error) => setError(reason.message));
  };
  return (
    <div className="head">
      <h2>{titleOf(feature)}</h2>
      {design.goal && <p>{design.goal}</p>}
      {stage.name === "designing" && design.blocks.length > 0 && (
        <p className="row left">
          <button className="action primary" disabled={isWaiting || drawing || !design.title} onClick={() => act(createTickets(feature.id))}>Create tickets</button>
          {drawing && <small className="quiet">After the mockups are drawn</small>}
        </p>
      )}
      {stage.name === "planned" && <>
        <p>{tickets.length} {tickets.length === 1 ? "ticket" : "tickets"}, at most ${limit} together. Click one to read or change it. The last step, testing everything together, can cost up to $30 more.</p>
        <p className="row left">
          <button className="action primary" disabled={isWaiting} onClick={() => act(buildFeature(feature.id))}>Start the agents</button>
          <button className="action" onClick={onAddTicket}>Add a ticket</button>
          <button className="action" disabled={isWaiting} onClick={() => act(unplanFeature(feature.id))}>Back to the design</button>
        </p>
      </>}
      {stage.name === "building" && <>
        <p role="status">
          {stage.whole ? "All tickets are done and joined. Open the whole feature to see how it was tested, and to review it." : `${done} of ${tickets.length} tickets done.`}
          {" "}${feature.spent_usd.toFixed(2)} spent of at most ${limit + 30}.
        </p>
        <p className="row left">
          {stage.whole && <button className="action primary" onClick={() => stage.whole && go({ type: "run", id: stage.whole })}>Open the whole feature</button>}
          {!stage.whole && (stage.paused
            ? <button className="action primary" disabled={isBusy} onClick={() => act(resumeFeature(feature.id, null))}>Resume all</button>
            : <button className="action" disabled={isBusy} onClick={() => act(pauseFeature(feature.id, null))}>Pause all</button>)}
          {!stage.whole && <button className="action" onClick={onAddTicket}>Add a ticket</button>}
        </p>
      </>}
      {stage.name !== "designing" && (
        <p className="switch" role="group" aria-label="Show the tickets">
          <button aria-pressed={!isBoard} onClick={() => onBoard(false)}>On the map</button><button aria-pressed={isBoard} onClick={() => onBoard(true)}>On a board</button>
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
      <details><summary>More</summary><p>{feature.cost_usd > 0 && <>Designing cost ${feature.cost_usd.toFixed(2)}. </>}<button className="action" onClick={remove}>Delete this feature</button></p></details>
    </div>
  );
}

export function DesignView({ graph: whole, store, id }: { graph: Graph; store: FeatureStore; id: string | undefined }) {
  const feature = store.features?.find((feature) => feature.id === id);
  const [selection, setSelection] = useState<Selection>();
  const [place, setPlace] = useState<Place>();
  const [ticket, setTicket] = useState<number>();
  const [isBoard, setIsBoard] = useState(false);
  const [target, setTarget] = useState<{ ids: string[]; count: number }>();
  const [error, setError] = useState<string>();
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
  const graph = useMemo(() => planned(useful, design), [useful, key]);
  const goTo = (ids: string[]) => setTarget((old) => ({ ids, count: (old?.count ?? 0) + 1 }));

  // A feature that starts with what the user just did keeps what is selected.
  const started = useRef<string>(undefined);
  useEffect(() => {
    if (id !== undefined && id === started.current) return;
    started.current = undefined;
    setSelection(undefined); setPlace(undefined); setTicket(undefined); setMine(undefined); setIsBoard(false);
  }, [id]);
  // Another design is open, or Claude has drawn: show where it is.
  const blocks = (feature?.design.blocks ?? []).map(idOf).join("\n");
  const isThinking = feature?.busy === "thinking";
  const wasThinking = useRef(false);
  useEffect(() => {
    if (blocks && (wasThinking.current || !target) && !isThinking) goTo(blocks.split("\n"));
    wasThinking.current = isThinking;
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
  function save(next: Design) {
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
    const added = addBlock(design, whole, kind, place?.id.startsWith("cell:") || place?.id.startsWith("row:") ? place.id.split(":")[1] ?? "" : "");
    save(added.design);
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
  const clear = () => { setSelection(undefined); setPlace(undefined); setTicket(undefined); };
  const showBlock = (id: string) => { setIsBoard(false); setTicket(undefined); setSelection({ type: "node", id }); goTo([id]); };

  return (
    <main>
      <section className="framed" aria-label="Design on the map">
        <div className="bar">
          <ModeSwitch mode="design" />
          <select aria-label="Feature" value={feature?.id ?? ""} onChange={(event) => go({ type: "design", id: event.target.value || undefined })}>
            <option value="">New feature</option>
            {store.features?.map((feature) => <option key={feature.id} value={feature.id}>{titleOf(feature)}</option>)}
          </select>
          {!isLocked && <span className="add" role="toolbar" aria-label="Add a block">Add {KINDS.map((kind) => <button key={kind} className="action" data-kind={kind} onClick={() => add(kind)}>{kind}</button>)}</span>}
          {!isBoard && <><Find graph={graph} onChoose={showBlock} />{notice}</>}
          {(error || store.error) && <p role="alert">{error ?? store.error}</p>}
        </div>
        {isBoard && feature
          ? <Board feature={feature} chosen={ticket} onChoose={(number) => { setSelection(undefined); setTicket(number); }} />
          : <MapCanvas
              graph={graph} drawn={drawn} live={live} selection={selection} target={target}
              onSelect={(selection) => { clear(); if (selection?.type === "node" && tickets.has(selection.id) && feature?.stage.name !== "designing") setTicket(tickets.get(selection.id)?.number); else setSelection(selection); }}
              design={{ sketches, drawing, tickets, place: place?.id, onPlace: (place) => { clear(); setPlace(place); }, onConnect: isLocked ? undefined : (a, b) => save(connect(design, whole, a, b)) }}
            />}
      </section>
      <aside className="design">
        <div className="scroll">
          {(selection || chosen) && <button className="action" onClick={clear}>Back to the feature</button>}
          {feature && chosen && <TicketPanel key={`${feature.id} ${chosen.number}`} feature={feature} ticket={chosen} onChange={store.replace} onBlock={(id) => { setIsBoard(false); setTicket(undefined); setSelection({ type: "node", id }); goTo([id]); }} onClose={clear} />}
          {!chosen && block && feature && (
            <BlockPanel
              key={idOf(block)} feature={{ ...feature, design }} block={block} graph={whole} today={drawn.get(idOf(block))} sketch={sketches.get(idOf(block))} isLocked={isLocked}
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
            <Transcript feature={feature} onChange={store.replace} />
          </> : <>
            <h2>Design a feature</h2>
            <p>Say what you want below. Claude reads your code, asks what it needs to know, and draws it on the map.</p>
            <p>Click a block, a box or the name of a row first when it is about that part. You can also add blocks yourself and connect them by dragging.</p>
          </>)}
        </div>
        {!chosen && (!feature || feature.stage.name === "designing") && (
          <Composer
            label="What you want" about={about} isBusy={isLocked} onClear={() => { setSelection(undefined); setPlace(undefined); }}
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
