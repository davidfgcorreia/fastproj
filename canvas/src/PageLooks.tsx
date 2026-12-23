import { useEffect, useRef, useState } from "react";
import { fetchPagePicture, type Look, type PageSpeed, type Report } from "./api";
import { type Box, differences, type Pixels } from "./differences";

const WORDS: Record<Look, string> = {
  same: "looks the same",
  different: "looks different",
  unsteady: "looks different each time, also before",
  unknown: "no picture from before",
};
const VIEWS = { before: "Before", after: "After", slide: "Slide" };
type View = keyof typeof VIEWS;
const STATES = { "": "Computer", "phone-": "Phone", "filled-": "With data" };
type StateName = keyof typeof STATES;

/** Loaded when it is first shown, because every request needs the key. */
export function usePagePicture(runId: string, page: number, version: Parameters<typeof fetchPagePicture>[2], isWanted: boolean) {
  const [url, setUrl] = useState<string>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!isWanted) return;
    let isCurrent = true;
    let made: string | undefined;
    fetchPagePicture(runId, page, version).then(
      (picture) => { if (isCurrent) { made = URL.createObjectURL(picture); setUrl(made); } },
      (reason: Error) => { if (isCurrent) setError(reason.message); },
    );
    return () => { isCurrent = false; if (made) URL.revokeObjectURL(made); setUrl(undefined); setError(undefined); };
  }, [runId, page, version, isWanted]);
  return { url, error };
}

/** The app sends whoever opens the page to another one, most often to sign in. */
export const asksToSignIn = (loaded: PageSpeed["before"]) => loaded.result === "failed" && /^It leads to .*(login|sign-?in|auth)/i.test(loaded.problem);

function summary({ before, after, look = "unknown", filled_look, phone_look, is_cut }: PageSpeed) {
  if (asksToSignIn(after) && asksToSignIn(before)) return "not seen, because fastproj could not sign in";
  if (after.result === "failed") return before.result === "failed" && before.problem === after.problem ? `${after.problem} It did before, too.` : after.problem;
  if (before.result === "absent") return "new page";
  if (look !== "same") return WORDS[look];
  if (filled_look === "different") return "differs with the data of the demo, which can also be new times or ids";
  if (phone_look === "different") return "looks different on a phone";
  return is_cut ? "looks the same, but parts that scroll were only compared as text" : WORDS[look];
}

async function read(url: string): Promise<Pixels> {
  const picture = new Image();
  picture.src = url;
  await picture.decode();
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [picture.naturalWidth, picture.naturalHeight];
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("this browser cannot compare pictures");
  context.drawImage(picture, 0, 0);
  return context.getImageData(0, 0, canvas.width, canvas.height);
}

type Marked = { width: number; height: number; boxes: Box[] };

/** Where the two pictures differ, for each of them. */
function useMarks(before: string | undefined, after: string | undefined) {
  const [marks, setMarks] = useState<{ before: Marked; after: Marked }>();
  useEffect(() => {
    setMarks(undefined);
    if (!before || !after) return;
    let isCurrent = true;
    Promise.all([read(before), read(after)]).then(([one, other]) => {
      if (!isCurrent) return;
      const found = differences(one, other);
      const mark = ({ width, height }: Pixels, boxes: Box[]) => ({ width, height, boxes });
      setMarks({ before: mark(one, found.before), after: mark(other, found.after) });
    }, () => { /* The pictures still show. */ });
    return () => { isCurrent = false; };
  }, [before, after]);
  return marks;
}

const Shown = ({ url, alt, marked }: { url: string; alt: string; marked: Marked | undefined }) => (
  <figure>
    <img src={url} alt={alt} />
    {marked?.boxes.map(({ x, y, width, height }, index) => (
      <i key={index} className="spot" style={{ left: `${(100 * x) / marked.width}%`, top: `${(100 * y) / marked.height}%`, width: `${(100 * width) / marked.width}%`, height: `${(100 * height) / marked.height}%` }} />
    ))}
  </figure>
);

function PageLook({ runId, page, index }: { runId: string; page: PageSpeed; index: number }) {
  const look = page.look ?? "unknown";
  const hasBefore = look !== "unknown";
  const [isOpen, setIsOpen] = useState(false);
  const [view, setView] = useState<View>("after");
  const [at, setAt] = useState(50);
  // Reports from before there were such pictures have none of them.
  const looks: Partial<Record<StateName, Look>> = {
    "": look,
    ...(page.phone_look && (page.phone_look !== "unknown" || page.before.result === "absent") && { "phone-": page.phone_look }),
    ...((page.filled_look === "same" || page.filled_look === "different") && { "filled-": page.filled_look }),
  };
  const states = Object.keys(looks) as StateName[];
  const [state, setState] = useState<StateName>(states.find((name) => looks[name] === "different") ?? "");
  const before = usePagePicture(runId, index, `${state}before`, isOpen && hasBefore);
  const after = usePagePicture(runId, index, `${state}after`, isOpen);
  const marks = useMarks(before.url, after.url);
  const dialog = useRef<HTMLDialogElement>(null);
  const error = before.error ?? after.error;
  const count = marks?.after.boxes.length || marks?.before.boxes.length;
  // A page that leads elsewhere shows how that one looks.
  const isChanged = page.after.result === "failed" ? page.before.result !== "failed" : Object.values(looks).includes("different");
  return (
    <li>
      <button onClick={() => { setIsOpen(true); dialog.current?.showModal(); }}>
        {page.path}<small className={isChanged ? "changed" : "quiet"}>{summary(page)}</small>
      </button>
      <dialog ref={dialog} className="page-look" aria-label={`How ${page.path} looks`} onClose={() => setIsOpen(false)}>
        <div className="row">
          <b>{page.path}</b>
          {hasBefore && <span className="switch" role="group" aria-label="Version">{(Object.keys(VIEWS) as View[]).map((name) => (
            <button key={name} aria-pressed={view === name} onClick={() => setView(name)}>{VIEWS[name]}</button>
          ))}</span>}
          {states.length > 1 && <span className="switch" role="group" aria-label="Seen on">{states.map((name) => (
            <button key={name} aria-pressed={state === name} onClick={() => setState(name)}>{STATES[name]}</button>
          ))}</span>}
          <button className="action" onClick={() => dialog.current?.close()}>Close</button>
        </div>
        <p className="quiet" role="status">{!hasBefore ? "There is no picture from before." : !marks ? "Comparing…" : !count ? "Both look the same." : view === "slide" ? "Before is on the left, after on the right." : count === 1 ? "The frame shows what is different." : "The frames show what is different."}</p>
        {view === "slide" && before.url && after.url && <input type="range" min={0} max={100} value={at} aria-label="How much of the version from before shows" onChange={(event) => setAt(Number(event.target.value))} />}
        {error && <p role="alert">{error}</p>}
        <div className="look" data-phone={state === "phone-"}>
          {view === "before" && before.url && <Shown url={before.url} alt={`${page.path} before the change`} marked={marks?.before} />}
          {view !== "before" && after.url && <Shown url={after.url} alt={`${page.path} after the change`} marked={view === "after" ? marks?.after : undefined} />}
          {view === "slide" && before.url && after.url && <figure className="over" style={{ clipPath: `inset(0 ${100 - at}% 0 0)` }}><img src={before.url} alt={`${page.path} before the change`} /></figure>}
          {view === "slide" && before.url && after.url && <i className="edge" style={{ left: `${at}%` }} />}
        </div>
      </dialog>
    </li>
  );
}

/** Pictures of the measured pages, to notice what a change did to pages that the demo does not show. */
export function PageLooks({ runId, report }: { runId: string; report: Report }) {
  // Reports from before there were pictures.
  if (!report.pages.some(({ look }) => look)) return null;
  return (
    <>
      <h3>How pages look</h3>
      <ul>{report.pages.map((page, index) => <PageLook key={page.path} runId={runId} page={page} index={index} />)}</ul>
    </>
  );
}

/** The page that shows the change best, large, with what was there before under a slider. */
export function CoverLook({ runId, page, index, onTry }: { runId: string; page: PageSpeed; index: number; onTry: (() => void) | undefined }) {
  const hasBefore = page.look === "different";
  const [at, setAt] = useState(50);
  const before = usePagePicture(runId, index, "before", hasBefore);
  const after = usePagePicture(runId, index, "after", true);
  const marks = useMarks(before.url, after.url);
  // The slider starts in the middle of what is different, so both versions of it can be seen.
  const spot = marks?.after.boxes[0] ?? marks?.before.boxes[0];
  const width = marks?.after.width;
  useEffect(() => { if (spot && width) setAt(Math.min(92, Math.max(8, (100 * (spot.x + spot.width / 2)) / width))); }, [spot, width]);
  if (after.error || !after.url) return null;
  return (
    <figure className="cover-look">
      <div className="pictures">
        <Shown url={after.url} alt={`${page.path} after the change`} marked={marks?.after} />
        {before.url && <>
          <div className="over" style={{ clipPath: `inset(0 ${100 - at}% 0 0)` }}><img src={before.url} alt={`${page.path} before the change`} /></div>
          <i className="edge" style={{ left: `${at}%` }} />
          <span className="side">Before</span><span className="side after">After</span>
          <input type="range" min={0} max={100} value={at} aria-label="How much of the version from before shows" onChange={(event) => setAt(Number(event.target.value))} />
        </>}
      </div>
      <figcaption><span>{page.path}{page.before.result === "absent" && ", a new page"}{before.url && ". Drag to compare."}</span>{onTry && <button className="action" onClick={onTry}>Try it live</button>}</figcaption>
    </figure>
  );
}
