import type { LiveControls } from "./live";

export function LivePage({ label, controls: { live, show, load, back, close } }: { label: string; controls: LiveControls }) {
  return (
    <div className="live nodrag nopan nokey" onClick={(event) => event.stopPropagation()}>
      {!live && <button className="action" onClick={show} aria-label={`Show live ${label}`}>Show live</button>}
      {live && (
        <div className="row">
          <button className="action" onClick={close} aria-label={`Close ${label}`}>Close</button>
          {live.step === "open" && <button className="action" onClick={back}>Back to {label}</button>}
        </div>
      )}
      {live?.step === "asking" && (
        <form onSubmit={(event) => {
          event.preventDefault();
          load(String(new FormData(event.currentTarget).get("path")));
        }}>
          <input name="path" defaultValue={label} aria-label="Page address" required />
          <button className="action">Load</button>
        </form>
      )}
      {live?.step === "starting" && <p role="status">Starting the app and playing its demo…</p>}
      {live?.step === "failed" && <pre className="nowheel" role="alert">{live.message}</pre>}
      {live?.step === "open" && (
        <div className="screen">
          <iframe key={live.visit} className="nodrag nowheel nopan" title={`Live page ${label}`} src={live.url} />
        </div>
      )}
    </div>
  );
}
