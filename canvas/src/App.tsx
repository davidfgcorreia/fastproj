import { useEffect, useMemo, useState } from "react";
import { type Analysis, fetchAnalysis, type Run } from "./api";
import { ArchitectureView } from "./ArchitectureView";
import { AttemptsView } from "./AttemptsView";
import { DesignView } from "./design/DesignView";
import { useFeatures } from "./design/features";
import { FilesView } from "./FilesView";
import { go, useRoute } from "./route";
import { ReviewStart } from "./ReviewStart";
import { useNews } from "./news";
import { useRuns } from "./runs";
import { Setup } from "./Setup";
import { RulesView } from "./RulesView";
import { RunView } from "./RunView";
import { Sidebar } from "./Sidebar";
import { TaskBar } from "./TaskBar";
import { tasksOf } from "./tasks";

export function App() {
  const [analysis, setAnalysis] = useState<Analysis>();
  const [error, setError] = useState<string>();
  const route = useRoute();
  const features = useFeatures();
  const { runs, error: runsError, replace, remove } = useRuns();

  const tasks = useMemo(() => runs && features.features && tasksOf(runs, features.features), [runs, features.features]);
  const news = useNews(tasks, analysis?.repo ?? "");

  useEffect(() => {
    fetchAnalysis().then(setAnalysis, (reason: Error) => setError(reason.message));
  }, []);

  if (error) return <main className="message"><h1>Could not read the repo</h1><pre>{error}</pre></main>;
  if (!analysis) return <main className="message"><p>Reading the code…</p></main>;
  const run = route.type === "run" ? runs?.find((run) => run.id === route.id) : undefined;
  const started = (run: Run) => { replace(run); go({ type: "run", id: run.id }); };
  return (
    <>
      <Sidebar repo={analysis.repo} route={route} />
      <TaskBar tasks={tasks} news={news} selected={route.type === "design" || route.type === "attempts" ? route.id : tasks?.find(({ id }) => id === run?.attempt?.group)?.id ?? run?.id} error={runsError} />
      {route.type === "repo" && route.view === "architecture" && <ArchitectureView graph={analysis.architecture} onStarted={started} />}
      {route.type === "repo" && route.view === "modules" && <FilesView graph={analysis.modules} onStarted={started} />}
      {route.type === "design" && <DesignView graph={analysis.architecture} store={features} id={route.id} />}
      {route.type === "pulls" && <ReviewStart onStarted={started} />}
      {route.type === "rules" && <RulesView onStarted={started} />}
      {route.type === "attempts" && runs && <AttemptsView runs={runs} id={route.id} onStarted={(started) => { started.forEach(replace); const group = started[0]?.attempt?.group; if (group) go({ type: "attempts", id: group }); }} onChange={replace} />}
      {route.type === "setup" && <Setup />}
      {run && <RunView key={run.id} run={run} repoGraph={analysis.architecture} onChange={replace} onDeleted={(id) => { remove(id); go({ type: "pulls" }); }} />}
      {route.type === "run" && !run && (
        <main className="message"><p>{runs ? "There is no run at this address." : "Reading the runs…"}</p></main>
      )}
    </>
  );
}
