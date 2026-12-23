import { useState } from "react";
import { type Feature, acceptTicket, nextLimit, pauseFeature, raiseLimit, resumeFeature, tellTicket, type Ticket, type TicketStatus, writeTicket } from "../api";
import { Prose } from "../Prose";
import { go } from "../route";
import { Composer } from "./Chat";
import { STATUS_WORDS } from "./features";

const MODELS = ["haiku", "sonnet", "opus"];
const COLUMNS: { name: string; holds: TicketStatus[] }[] = [
  { name: "To do", holds: ["to-do", "paused"] },
  { name: "Working", holds: ["working"] },
  { name: "Review", holds: ["review"] },
  { name: "Needs you", holds: ["needs-you"] },
  { name: "Done", holds: ["done"] },
];
const name = (id: string) => id.slice(id.indexOf(":") + 1);

export const NEW_TICKET: Ticket = {
  number: 0, title: "", description: "", blocks: [], files: [], done_when: [], waits_for: [], model: "sonnet", budget_usd: 30, run: null,
};

/** Tickets that can be built at the same time stand together. */
export function wavesOf(tickets: Ticket[]): Ticket[][] {
  const left = [...tickets];
  const waves: Ticket[][] = [];
  while (left.length > 0) {
    const open = new Set(left.map(({ number }) => number));
    const next = left.filter(({ waits_for }) => !waits_for.some((number) => open.has(number)));
    // A circle cannot be put in order, so what is left comes together.
    const wave = next.length > 0 ? next : [...left];
    waves.push(wave);
    for (const ticket of wave) left.splice(left.indexOf(ticket), 1);
  }
  return waves;
}

/** Before it starts: who goes first, and who works at the same time. */
function Order({ feature, chosen, onChoose }: { feature: Feature; chosen: number | undefined; onChoose: (number: number) => void }) {
  return (
    <div className="board order">
      {wavesOf(feature.tickets).map((wave, index) => (
        <section key={index} aria-label={`Step ${index + 1}`}>
          <h2>{index === 0 ? "First" : "Then"} {wave.length > 1 && <small>{wave.length} at the same time</small>}</h2>
          <ul>{wave.map((ticket) => (
            <li key={ticket.number}><button className="card" aria-pressed={ticket.number === chosen} onClick={() => onChoose(ticket.number)}>
              <small>#{ticket.number}</small><strong>{ticket.title}</strong><span>{ticket.model ?? "Default model"}, stops at ${ticket.budget_usd}</span>
            </button></li>
          ))}</ul>
        </section>
      ))}
      <section aria-label="At the end"><h2>At the end</h2><ul><li className="card"><strong>Join and test everything together</strong><span>By itself, stops at $30</span></li></ul></section>
    </div>
  );
}

export function Board({ feature, chosen, onChoose }: { feature: Feature; chosen: number | undefined; onChoose: (number: number) => void }) {
  if (feature.stage.name === "planned") return <Order feature={feature} chosen={chosen} onChoose={onChoose} />;
  const cards = feature.tickets.map((ticket, index) => ({ ticket, view: feature.progress[index] }));
  return (
    <div className="board">
      {COLUMNS.map(({ name: title, holds }) => {
        const own = cards.filter(({ view }) => view && holds.includes(view.status));
        return (
          <section key={title} aria-label={title}>
            <h2>{title} <small>{own.length}</small></h2>
            <ul>{own.map(({ ticket, view }) => (
              <li key={ticket.number}>
                <button className="card" aria-pressed={ticket.number === chosen} data-status={view?.status} onClick={() => onChoose(ticket.number)}>
                  <small>#{ticket.number}{ticket.model && ` · ${ticket.model}`}{view && view.cost_usd > 0 && ` · $${view.cost_usd.toFixed(2)}`}</small>
                  <strong>{ticket.title}</strong>
                  {view?.status === "paused" && <span>Paused</span>}
                  {view?.reason && <span className="reason">{view.reason.slice(0, 160)}</span>}
                  {view?.status === "to-do" && ticket.waits_for.length > 0 && <span>After {ticket.waits_for.map((number) => `#${number}`).join(", ")}</span>}
                </button>
              </li>
            ))}</ul>
          </section>
        );
      })}
    </div>
  );
}

const lines = (text: string) => text.split("\n").map((line) => line.trim()).filter(Boolean);

function TicketForm({ feature, ticket, onSaved, onCancel }: { feature: Feature; ticket: Ticket; onSaved: (feature: Feature) => void; onCancel: () => void }) {
  const [draft, setDraft] = useState(ticket);
  const [error, setError] = useState<string>();
  const set = (change: Partial<Ticket>) => setDraft((old) => ({ ...old, ...change }));
  const others = feature.tickets.filter((other) => other.number !== ticket.number);
  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      writeTicket(feature.id, { ...draft, done_when: draft.done_when.filter((line) => line.trim()) }).then(onSaved, (reason: Error) => setError(reason.message));
    }}>
      <label className="field">Title<input required value={draft.title} onChange={(event) => set({ title: event.target.value })} /></label>
      <label className="field">What to build<textarea required rows={6} value={draft.description} onChange={(event) => set({ description: event.target.value })} /></label>
      <label className="field">Done when<small>One per line</small><textarea rows={5} value={draft.done_when.join("\n")} onChange={(event) => set({ done_when: event.target.value.split("\n") })} /></label>
      <label className="field">Files<small>One per line</small><textarea rows={3} defaultValue={draft.files.join("\n")} onChange={(event) => set({ files: lines(event.target.value) })} /></label>
      <label className="field">Model<select value={draft.model ?? ""} onChange={(event) => set({ model: event.target.value || null })}>
        <option value="">Your account's default</option>{MODELS.map((model) => <option key={model}>{model}</option>)}
      </select></label>
      <label className="field">Spending limit in dollars<input type="number" min="0.5" step="0.5" value={draft.budget_usd} onChange={(event) => set({ budget_usd: Number(event.target.value) })} /></label>
      {others.length > 0 && <fieldset className="ask"><legend>Starts after</legend>{others.map((other) => (
        <label key={other.number}>
          <input type="checkbox" checked={draft.waits_for.includes(other.number)} onChange={() => set({
            waits_for: draft.waits_for.includes(other.number) ? draft.waits_for.filter((number) => number !== other.number) : [...draft.waits_for, other.number],
          })} />
          <span>#{other.number} {other.title}</span>
        </label>
      ))}</fieldset>}
      {error && <p role="alert">{error}</p>}
      <p className="row"><button className="action primary">Save ticket</button><button type="button" className="action" onClick={onCancel}>Cancel</button></p>
    </form>
  );
}

export function TicketPanel({ feature, ticket, onChange, onBlock, onClose }: {
  feature: Feature; ticket: Ticket; onChange: (feature: Feature) => void; onBlock: (id: string) => void; onClose: () => void;
}) {
  const [isEditing, setIsEditing] = useState(ticket.number === 0);
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(false);
  if (isEditing) {
    return <><h2>{ticket.number ? `Ticket #${ticket.number}` : "New ticket"}</h2>
      <TicketForm feature={feature} ticket={ticket} onSaved={(feature) => { onChange(feature); setIsEditing(false); if (!ticket.number) onClose(); }} onCancel={() => (ticket.number ? setIsEditing(false) : onClose())} /></>;
  }
  const view = feature.progress.find(({ number }) => number === ticket.number);
  const isBuilding = feature.stage.name === "building";
  const agreed = feature.agreements.filter(({ tickets }) => tickets.includes(ticket.number));
  const act = (work: Promise<Feature>) => {
    setIsBusy(true);
    setError(undefined);
    work.then(onChange, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  };
  const isStopped = view?.status === "paused" || (view?.status === "needs-you" && ticket.is_paused);
  return (
    <>
      <p className="kind">Ticket #{ticket.number} · {view && STATUS_WORDS[view.status]}{view && view.cost_usd > 0 && ` · $${view.cost_usd.toFixed(2)}`}</p>
      <h2>{ticket.title}</h2>
      {view?.reason && <pre className="reason">{view.reason}</pre>}
      {isBuilding && view?.status !== "done" && (
        <p className="row left">
          {isStopped ? <button className="action" disabled={isBusy} onClick={() => act(resumeFeature(feature.id, ticket.number))}>Resume</button>
            : <button className="action" disabled={isBusy} onClick={() => act(pauseFeature(feature.id, ticket.number))}>Pause</button>}
          {view?.status === "needs-you" && !isStopped && <button className="action" disabled={isBusy} onClick={() => act(resumeFeature(feature.id, ticket.number))}>Try again</button>}
          {view?.is_question && <button className="action primary" disabled={isBusy} onClick={() => act(acceptTicket(feature.id, ticket.number))}>It is right as it is</button>}
          {ticket.run && view?.is_over_limit && (
            <button className="action primary" disabled={isBusy} onClick={() => ticket.run && act(
              raiseLimit(ticket.run, nextLimit(view.cost_usd)).then(() => resumeFeature(feature.id, ticket.number)),
            )}>Allow ${nextLimit(view.cost_usd)} in total</button>
          )}
          {ticket.run && <button className="action" onClick={() => ticket.run && go({ type: "run", id: ticket.run })}>See its work</button>}
        </p>
      )}
      {view?.status === "done" && ticket.run && <button className="action" onClick={() => ticket.run && go({ type: "run", id: ticket.run })}>See its work</button>}
      {!ticket.run && <p><button className="action" onClick={() => setIsEditing(true)}>Edit</button></p>}
      {error && <p role="alert">{error}</p>}
      <div className="text"><Prose text={ticket.description} /></div>
      {ticket.done_when.length > 0 && <><h3>Done when</h3><ul className="plain">{ticket.done_when.map((line) => <li key={line}><Prose text={line} /></li>)}</ul></>}
      {ticket.blocks.length > 0 && <><h3>Blocks</h3><ul>{ticket.blocks.map((id) => <li key={id}><button onClick={() => onBlock(id)}>{name(id)}</button></li>)}</ul></>}
      {ticket.files.length > 0 && <><h3>Files it is expected to touch</h3><ul className="plain">{ticket.files.map((file) => <li key={file}><code>{file}</code></li>)}</ul></>}
      {agreed.length > 0 && <><h3>Agreed data formats</h3>{agreed.map(({ name, format, tickets }) => (
        <div key={name}><p><strong>{name}</strong> <small className="quiet">{tickets.map((number) => `#${number}`).join(", ")}</small></p><pre className="format">{format}</pre></div>
      ))}</>}
      {isBuilding && view?.status !== "done" && (
        <Composer label="Message to the agent" placeholder={ticket.run ? "Tell the agent something. It stops, reads it and goes on" : "Add something the agent has to know"} isBusy={isBusy}
          onSend={(text) => tellTicket(feature.id, ticket.number, text).then(onChange)} />
      )}
    </>
  );
}
