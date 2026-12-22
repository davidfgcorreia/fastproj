import type { LiveControls } from "./live";

export function LivePage({ label, controls: { live, show, load, close } }: { label: string; controls: LiveControls }) {
  return (
    <div className="live nodrag nopan nokey" onClick={(event) => event.stopPropagation()}>
      {!live && <button className="action" onClick={show} aria-label={`Show live ${label}`}>Show live</button>}
      {live && <button className="action" onClick={close} aria-label={`Close ${label}`}>Close</button>}
      {live?.step === "asking" && (
        <form onSubmit={(event) => {
          event.preventDefault();
          load(String(new FormData(event.currentTarget).get("path")));
        }}>
          <input name="path" defaultValue={label} aria-label="Page address" required />
          <button className="action">Load</button>
        </form>
      )}
      {live?.step === "starting" && <p role="status">Starting the app…</p>}
      {live?.step === "failed" && <pre className="nowheel" role="alert">{live.message}</pre>}
      {live?.step === "open" && <iframe className="nodrag nowheel nopan" title={`Live page ${label}`} src={live.url} />}
    </div>
  );
}
