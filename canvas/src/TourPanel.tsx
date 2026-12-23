import { useEffect, useState } from "react";
import { fetchTour, makeTour, type TourReply } from "./api";
import { poll } from "./poll";

const kindOf = (id: string) => id.slice(0, id.indexOf(":"));
const nameOf = (id: string) => id.slice(id.indexOf(":") + 1);
const EVERY_MS = 2000;
/** Survives a look at one of the blocks. */
let lastPlace = 0;

/** Goes over the map stop by stop. The map lights up what each one is about. */
export function TourPanel({ onStop, onOpen, onEnd }: { onStop: (blocks: string[]) => void; onOpen: (id: string) => void; onEnd: () => void }) {
  const [reply, setReply] = useState<TourReply>();
  const [place, setPlace] = useState(lastPlace);
  const [failure, setFailure] = useState<string>();
  const [round, setRound] = useState(0);
  const fail = (reason: Error) => setFailure(reason.message);
  const isBusy = reply?.is_running ?? false;
  useEffect(() => poll(fetchTour, setReply, fail, isBusy ? EVERY_MS : undefined), [isBusy, round]);
  const tour = reply?.tour;
  const error = failure ?? reply?.problem;
  const stop = tour?.stops[Math.min(place, tour.stops.length - 1)];
  const turn = (to: number) => { lastPlace = to; setPlace(to); };
  useEffect(() => { if (stop) onStop(stop.blocks); }, [stop]);
  const count = tour?.stops.length ?? 0;
  useEffect(() => {
    const step = (event: KeyboardEvent) => {
      if (event.target instanceof HTMLElement && event.target.closest("input, textarea, select, [role=dialog]")) return;
      if (event.key === "ArrowRight" && place < count - 1) turn(place + 1);
      if (event.key === "ArrowLeft" && place > 0) turn(place - 1);
    };
    window.addEventListener("keydown", step);
    return () => window.removeEventListener("keydown", step);
  }, [place, count]);
  const make = () => {
    setFailure(undefined);
    makeTour().then(() => { turn(0); setRound((round) => round + 1); }, fail);
  };
  if (!stop || !tour) return (
    <>
      <h2>A tour of this project</h2>
      <p>Claude reads the code and explains the important parts, one after the other. The map shows what each one is about.</p>
      {error && <p role="alert">{error}</p>}
      {!reply && !error && <p role="status">Looking for a tour…</p>}
      {isBusy && <p role="status">Claude is reading the code. This takes a few minutes. You can leave this page.</p>}
      {reply && !isBusy && <><p className="row left"><button className="action primary" onClick={make}>Make the tour</button><button className="action" onClick={onEnd}>Not now</button></p><p className="quiet">This costs up to $1.50. The tour is kept, so you only pay once.</p></>}
    </>
  );
  const isLast = place >= count - 1;
  return (
    <>
      <p className="row"><small className="quiet">Stop {place + 1} of {count}</small><button className="link" onClick={onEnd}>End the tour</button></p>
      <div className="steps" aria-hidden="true">{tour.stops.map((_, index) => <i key={index} data-done={index <= place} />)}</div>
      {place === 0 && <p className="about">{tour.about}</p>}
      <h2>{stop.title}</h2>
      <p>{stop.text}</p>
      <p className="row left">
        <button className="action" disabled={place === 0} onClick={() => turn(place - 1)}>Back</button>
        <button className="action primary" onClick={() => (isLast ? onEnd() : turn(place + 1))}>{isLast ? "Finish" : "Next"}</button>
      </p>
      <h3>On the map</h3>
      <ol className="trail">{stop.blocks.map((block) => (
        <li key={block}><p className="kind" data-kind={kindOf(block)}>{kindOf(block)}</p><button onClick={() => onOpen(block)}><strong>{nameOf(block)}</strong></button></li>
      ))}</ol>
      {tour.behind > 0 && <p className="quiet">{tour.behind === 1 ? "One commit was" : `${tour.behind} commits were`} made after this tour. <button className="link" disabled={isBusy} onClick={make}>{isBusy ? "Claude is reading the code…" : "Make a new one, up to $1.50"}</button></p>}
      {error && <p role="alert">{error}</p>}
    </>
  );
}
