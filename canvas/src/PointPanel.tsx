import { useEffect, useState } from "react";
import { type DesignBlock, drawPage, resumeRun, type Run, startTask } from "./api";
import { handOver } from "./attempts";
import { changeBlock } from "./design/model";
import type { Pointed } from "./live";
import { go } from "./route";
import { componentsOf, describePick, titleOf } from "./point";
import type { ShownGraph } from "./simplify";

const MODELS = ["haiku", "sonnet", "opus"];
const NO_DESIGN = { title: "", goal: "", blocks: [] as DesignBlock[], links: [] };

type Drawing = { step: "drawing" } | { step: "done"; picture: string } | { step: "failed"; message: string };

/** Asks for a change of what the user clicked in a live page. With `run`, its agent gets the request. Without one a new agent starts. */
export function PointPanel({ pointed: { pick, page, block }, graph, run, onSent, onClose }: { pointed: Pointed; graph: ShownGraph; run?: Run; onSent: (run: Run) => void; onClose: () => void }) {
  const components = componentsOf(pick, graph);
  const [wish, setWish] = useState("");
  const [chosen, setChosen] = useState(components[0]?.id ?? "");
  const [model, setModel] = useState("sonnet");
  const [limit, setLimit] = useState(10);
  const [drawing, setDrawing] = useState<Drawing>({ step: "drawing" });
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string>();
  const runId = run?.id;
  useEffect(() => {
    let isCurrent = true;
    setDrawing({ step: "drawing" });
    drawPage(runId, page).then(
      (picture) => isCurrent && setDrawing({ step: "done", picture }),
      (reason: Error) => isCurrent && setDrawing({ step: "failed", message: reason.message }),
    );
    return () => { isCurrent = false; };
  }, [runId, page]);

  const component = components.find(({ id }) => id === chosen);
  const place = describePick(pick, component, components);
  const describeTask = () => {
    const about = component ?? graph.nodes.find(({ id }) => id === block);
    const { blocks } = about ? changeBlock(NO_DESIGN, about) : NO_DESIGN;
    return { title: titleOf(wish), goal: `${wish.trim()}\n\n${place}`, blocks, picture: drawing.step === "done" ? drawing.picture : undefined };
  };
  const send = () => {
    const { goal, picture, ...task } = describeTask();
    if (run) return resumeRun(run.id, goal, picture);
    return startTask({ ...task, goal, picture, options: { model: model || null, budget_usd: limit } });
  };
  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      setIsBusy(true);
      setError(undefined);
      send().then(onSent, (reason: Error) => { setError(reason.message); setIsBusy(false); });
    }}>
      <h2>Ask for a change here</h2>
      {drawing.step === "drawing" && <p role="status">Taking a picture of it…</p>}
      {drawing.step === "done" && <img className="drawn" src={`data:image/jpeg;base64,${drawing.picture}`} alt="The page, with a frame around what you chose" />}
      {drawing.step === "failed" && <p className="quiet">There is no picture: {drawing.message}. The agent still gets the element and its place in the code.</p>}
      <label className="field">What should change?<textarea autoFocus required rows={4} value={wish} onChange={(event) => setWish(event.target.value)} /></label>
      {components.length > 0
        ? <label className="field">Where it probably comes from<select value={chosen} onChange={(event) => setChosen(event.target.value)}>
          {components.map(({ id, label, location }) => <option key={id} value={id}>{label} · {location.file}</option>)}
          <option value="">I don't know</option>
        </select></label>
        : <p className="quiet">No component of the map is around it, so the agent looks for the code itself.</p>}
      {!run && (
        <div className="pair">
          <label className="field">Model<select value={model} onChange={(event) => setModel(event.target.value)}>
            <option value="">Your account's default</option>{MODELS.map((model) => <option key={model}>{model}</option>)}
          </select></label>
          <label className="field">Limit in dollars<input type="number" required min="0.5" step="0.5" value={limit} onChange={(event) => setLimit(Number(event.target.value))} /></label>
        </div>
      )}
      <details><summary>What else the agent is told</summary><pre className="told">{place}</pre></details>
      <p className="quiet">{run ? "The agent of this review makes the change. The live page closes while it works." : "The agent works on a copy of your last commit. You review its work before anything is merged."}</p>
      {error && <p role="alert">{error}</p>}
      <p className="row left"><button className="action primary" disabled={isBusy || drawing.step === "drawing"}>{isBusy ? "Sending…" : run ? "Send to the agent" : "Start an agent"}</button>{!run && <button type="button" className="action" disabled={!wish.trim() || drawing.step === "drawing"} onClick={() => { handOver(describeTask()); go({ type: "attempts", id: undefined }); }}>Try several ways</button>}<button type="button" className="action" onClick={onClose}>Cancel</button></p>
    </form>
  );
}
