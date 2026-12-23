import { useEffect, useRef, useState } from "react";
import type { PageCopy, PointedAt } from "./api";
import type { LiveControls } from "./live";

type Told = { fastproj: true } & ({ type: "picked"; pick: PointedAt; page: PageCopy } | { type: "failed"; message: string } | { type: "stopped" });

/** The app in a frame. The user can use it, or choose something in it to ask for a change. */
function Screen({ label, url, point, children }: { label: string; url: string; point: LiveControls["point"]; children: React.ReactNode }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const [isChoosing, setIsChoosing] = useState(false);
  const [problem, setProblem] = useState<string>();
  const { origin } = new URL(url);
  useEffect(() => {
    const listen = ({ source, origin: from, data }: MessageEvent<Told | undefined>) => {
      if (source !== frame.current?.contentWindow || from !== origin || !data?.fastproj) return;
      setIsChoosing(false);
      if (data.type === "failed") setProblem(data.message);
      if (data.type === "picked") point?.(data.pick, data.page);
    };
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  }, [origin, point]);
  const choose = (type: "pick" | "stop") => {
    setProblem(undefined);
    setIsChoosing(type === "pick");
    frame.current?.contentWindow?.postMessage({ fastproj: true, type }, origin);
  };
  return (
    <>
      <div className="row">
        {children}
        {point && <button className="action" aria-pressed={isChoosing} onClick={() => choose(isChoosing ? "stop" : "pick")}>{isChoosing ? "Stop choosing" : "Ask for a change"}</button>}
        {isChoosing && <small role="status">Click what should change. The up arrow takes a larger part.</small>}
        {problem && <small role="alert">{problem}</small>}
      </div>
      <div className="screen"><iframe ref={frame} className="nodrag nowheel nopan" title={`Live page ${label}`} src={url} /></div>
    </>
  );
}

export function LivePage({ label, controls: { live, show, load, back, close, point } }: { label: string; controls: LiveControls }) {
  const closing = <button className="action" onClick={close} aria-label={`Close ${label}`}>Close</button>;
  return (
    <div className="live nodrag nopan nokey" onClick={(event) => event.stopPropagation()}>
      {!live && <button className="action" onClick={show} aria-label={`Show live ${label}`}>Show live</button>}
      {live && live.step !== "open" && <div className="row">{closing}</div>}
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
        <Screen key={live.visit} label={label} url={live.url} point={point}>
          {closing}<button className="action" onClick={back}>Back to {label}</button>
        </Screen>
      )}
    </div>
  );
}
