import { useEffect, useRef, useState } from "react";
import { fetchPagePicture, type Look, type PageSpeed, type Report } from "./api";

const WORDS: Record<Look, string> = {
  same: "looks the same",
  different: "looks different",
  unsteady: "looks different each time, also before",
  unknown: "no picture from before",
};
const VIEWS = { before: "Before", after: "After", difference: "Difference" };
type View = keyof typeof VIEWS;

/** Loaded when it is first shown, because every request needs the key. */
function usePicture(runId: string, page: number, version: "before" | "after", isWanted: boolean) {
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

function PageLook({ runId, page, index }: { runId: string; page: PageSpeed; index: number }) {
  const look = page.look ?? "unknown";
  const hasBefore = look !== "unknown";
  const [isOpen, setIsOpen] = useState(false);
  const [view, setView] = useState<View>("after");
  const before = usePicture(runId, index, "before", isOpen && hasBefore);
  const after = usePicture(runId, index, "after", isOpen);
  const dialog = useRef<HTMLDialogElement>(null);
  const error = before.error ?? after.error;
  return (
    <li>
      <button onClick={() => { setIsOpen(true); dialog.current?.showModal(); }}>
        {page.path}<small className={look === "different" ? "changed" : "quiet"}>{page.before.result === "absent" ? "new page" : WORDS[look]}</small>
      </button>
      <dialog ref={dialog} aria-label={`How ${page.path} looks`} onClose={() => setIsOpen(false)}>
        <p className="row">
          <b>{page.path}</b>
          {hasBefore && (Object.keys(VIEWS) as View[]).map((name) => (
            <button key={name} className="action" aria-pressed={view === name} onClick={() => setView(name)}>{VIEWS[name]}</button>
          ))}
          <button className="action" onClick={() => dialog.current?.close()}>Close</button>
        </p>
        {view === "difference" && <p className="quiet">Black is the same in both.</p>}
        {error && <p role="alert">{error}</p>}
        <div className={`look ${view}`}>
          {before.url && view !== "after" && <img src={before.url} alt={`${page.path} before the change`} />}
          {after.url && view !== "before" && <img src={after.url} alt={`${page.path} after the change`} />}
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
