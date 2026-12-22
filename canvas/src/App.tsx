import { useEffect, useState } from "react";
import { type Analysis, fetchAnalysis, type Run } from "./api";
import { ArchitectureView } from "./ArchitectureView";
import { DesignView } from "./design/DesignView";
import { useFeatures } from "./design/features";
import { RepoView } from "./RepoView";
import { go, useRoute } from "./route";
import { ReviewStart } from "./ReviewStart";
import { RunList } from "./RunList";
import { useRuns } from "./runs";
import { Setup } from "./Setup";
import { RunView } from "./RunView";

const VIEWS = { architecture: "Architecture", modules: "Files" } as const;

export function App() {
  const [analysis, setAnalysis] = useState<Analysis>();
  const [error, setError] = useState<string>();
  const route = useRoute();
  const features = useFeatures();
  const { runs, error: runsError, replace, remove } = useRuns();

  useEffect(() => {
    fetchAnalysis().then(setAnalysis, (reason: Error) => setError(reason.message));
  }, []);

  if (error) return <main className="message"><h1>Could not read the repo</h1><pre>{error}</pre></main>;
  if (!analysis) return <main className="message"><p>Reading the code…</p></main>;
  const run = route.type === "run" ? runs?.find((run) => run.id === route.id) : undefined;
  const started = (run: Run) => { replace(run); go({ type: "run", id: run.id }); };
  return (
    <>
      <header>
        <strong>{analysis.repo}</strong>
        <nav aria-label="Repo views">{(["architecture", "modules"] as const).map((view) => (
          <button key={view} aria-pressed={(route.type === "repo" && route.view === view) || (route.type === "design" && view === "architecture")} onClick={() => go({ type: "repo", view })}>
            {VIEWS[view]}
          </button>
        ))}
          <button aria-pressed={route.type === "pulls"} onClick={() => go({ type: "pulls" })}>Review</button>
          <button aria-pressed={route.type === "setup"} onClick={() => go({ type: "setup" })}>Setup</button>
        </nav>
        <RunList runs={runs} features={features.features} selected={route.type === "design" ? route.id : run?.id} />
        {runsError && <span role="alert" title={runsError}>Could not read the runs</span>}
      </header>
      {route.type === "repo" && route.view === "architecture" && <ArchitectureView graph={analysis.architecture} />}
      {route.type === "repo" && route.view === "modules" && <RepoView graph={analysis.modules} />}
      {route.type === "design" && <DesignView graph={analysis.architecture} store={features} id={route.id} />}
      {route.type === "pulls" && <ReviewStart onStarted={started} />}
      {route.type === "setup" && <Setup />}
      {run && <RunView key={run.id} run={run} repoGraph={analysis.architecture} onChange={replace} onDeleted={(id) => { remove(id); go({ type: "repo", view: "architecture" }); }} />}
      {route.type === "run" && !run && (
        <main className="message"><p>{runs ? "There is no run at this address." : "Reading the runs…"}</p></main>
      )}
    </>
  );
}
