import { useEffect, useRef, useState } from "react";
import { type DemoStep, fetchPicture, type Recording } from "./api";
import { Icon } from "./Icons";

const PICTURE = { width: 1280, height: 800 };
const PACE = 1600;
/** So many steps are listed at first. What follows them in the panel stays near. */
const LISTED = 6;

export function describe(step: DemoStep): string {
  switch (step.do) {
    case "visit": return `Open ${step.path}`;
    case "fill": return `Write “${step.value}” in ${step.field}`;
    case "click": return `Click “${step.text}”`;
    case "see": return `See “${step.text}”`;
  }
}

/** The pictures of a demo by step. They are loaded once, because every request needs the key. */
function usePictures(runId: string, recording: Recording) {
  const [pictures, setPictures] = useState<ReadonlyMap<number, string>>(new Map());
  useEffect(() => {
    let isCurrent = true;
    const made: string[] = [];
    recording.steps.forEach((_, index) => {
      fetchPicture(runId, index).then((picture) => {
        const url = URL.createObjectURL(picture);
        made.push(url);
        if (isCurrent) setPictures((old) => new Map(old).set(index, url));
        else URL.revokeObjectURL(url);
      }, () => { /* The step list still says what happened. */ });
    });
    return () => { isCurrent = false; made.forEach(URL.revokeObjectURL); };
  }, [runId, recording]);
  return pictures;
}

function Stage({ recording, pictures, index, onIndex, isPlaying, onPlaying }: {
  recording: Recording; pictures: ReadonlyMap<number, string>; index: number; onIndex: (index: number) => void;
  isPlaying: boolean; onPlaying: (isPlaying: boolean) => void;
}) {
  const last = recording.steps.length - 1;
  const played = recording.steps[index];
  if (!played) return null;
  // The picture shows the result of a step, so the pointer belongs on the one before it.
  const [x, y] = recording.steps[index + 1]?.at ?? [undefined, undefined];
  return (
    <figure className="stage">
      <div className="picture" style={{ aspectRatio: `${PICTURE.width} / ${PICTURE.height}` }}>
        {pictures.has(index) && <img src={pictures.get(index)} alt={`The app after step ${index + 1}: ${describe(played)}`} />}
        {x !== undefined && y !== undefined && (
          <i className="pointer" style={{ left: `${(x / PICTURE.width) * 100}%`, top: `${(y / PICTURE.height) * 100}%` }} />
        )}
      </div>
      <figcaption>
        <span aria-live="polite"><b>{index + 1}/{last + 1}</b> {played.why || describe(played)}</span>
        <span className="controls">
          <button className="action only-icon" title="Previous step" disabled={index === 0} onClick={() => { onPlaying(false); onIndex(index - 1); }} aria-label="Previous step"><Icon name="previous" /></button>
          <button className="action" onClick={() => { if (!isPlaying && index === last) onIndex(0); onPlaying(!isPlaying); }}>
            <Icon name={isPlaying ? "pause" : "play"} />{isPlaying ? "Pause" : "Play"}
          </button>
          <button className="action only-icon" title="Next step" disabled={index === last} onClick={() => { onPlaying(false); onIndex(index + 1); }} aria-label="Next step"><Icon name="next" /></button>
        </span>
      </figcaption>
    </figure>
  );
}

/** The page where the demo shows the feature. */
export const pageOf = ({ steps }: Recording) => steps.flatMap((step) => (step.do === "visit" && !step.is_start ? [step.path] : [])).at(-1)
  ?? steps.flatMap((step) => (step.do === "visit" ? [step.path] : [])).at(-1);

/** Shows the end of the demo first, and plays it on request. */
function usePlaying(last: number) {
  const [index, setIndex] = useState(last);
  const [isPlaying, setIsPlaying] = useState(false);
  useEffect(() => {
    if (!isPlaying) return;
    if (index >= last) { setIsPlaying(false); return; }
    const timer = setTimeout(() => setIndex(index + 1), PACE);
    return () => clearTimeout(timer);
  }, [isPlaying, index, last]);
  return { index, setIndex, isPlaying, setIsPlaying };
}

/** Only the pictures, without the list of steps. */
export function DemoStage({ runId, recording }: { runId: string; recording: Recording }) {
  const pictures = usePictures(runId, recording);
  const { index, setIndex, isPlaying, setIsPlaying } = usePlaying(recording.steps.length - 1);
  return <Stage {...{ recording, pictures, index, isPlaying }} onIndex={setIndex} onPlaying={setIsPlaying} />;
}

export function DemoPlayer({ runId, recording, onTry }: { runId: string; recording: Recording; onTry: ((path: string) => void) | undefined }) {
  const pictures = usePictures(runId, recording);
  const last = recording.steps.length - 1;
  const path = pageOf(recording);
  const { index, setIndex, isPlaying, setIsPlaying } = usePlaying(last);
  const [isWhole, setIsWhole] = useState(last <= LISTED);
  const large = useRef<HTMLDialogElement>(null);

  const stage = <Stage {...{ recording, pictures, index, isPlaying }} onIndex={setIndex} onPlaying={setIsPlaying} />;
  return (
    <>
      <h3>Demo</h3>
      {stage}
      <button className="action" onClick={() => large.current?.showModal()}><Icon name="enlarge" />Show large</button>
      <dialog ref={large} aria-label="Demo">
        {stage}
        <button className="action" onClick={() => large.current?.close()}>Close</button>
      </dialog>
      {recording.errors.length > 0 && <>
        <p className="failed">Errors in the pages during the demo:</p>
        <pre className="reason">{recording.errors.join("\n")}</pre>
      </>}
      <h3>How to check it yourself</h3>
      {path && onTry
        ? <p><button className="action primary" onClick={() => onTry(path)}>Open {path.split(/[?#]/)[0]} live</button></p>
        : <p>Press “Show live” on a page of the map, then:</p>}
      <ol className="howto">{recording.steps.slice(0, isWhole ? undefined : LISTED).map((played, step) => (
        <li key={step} aria-current={step === index}>
          <button onClick={() => { setIsPlaying(false); setIndex(step); }}>
            {describe(played)}{played.why && <small>{played.why}</small>}
          </button>
          {played.problem && <pre className="reason" role="alert">{played.problem}</pre>}
        </li>
      ))}</ol>
      {!isWhole && <button className="action" onClick={() => setIsWhole(true)}>Show all {last + 1} steps</button>}
    </>
  );
}
