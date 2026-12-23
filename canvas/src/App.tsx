import { type ComponentProps, useEffect, useMemo, useState } from "react";
import type { Run } from "./api";
import { ArchitectureView } from "./ArchitectureView";
import { AttemptsView } from "./AttemptsView";
import { useCode } from "./code";
import { DesignView } from "./design/DesignView";
import { useFeatures } from "./design/features";
import { FilesView } from "./FilesView";
import { Home } from "./Home";
import { Palette } from "./Palette";
import { go, useRoute } from "./route";
import { ReviewStart } from "./ReviewStart";
import { useNews } from "./news";
import { useRuns } from "./runs";
import { Setup } from "./Setup";
import { NetView } from "./NetView";
import { PromisesView } from "./PromisesView";
import { RulesView } from "./RulesView";
import { RunView } from "./RunView";
import { Sidebar } from "./Sidebar";
import { SpeedView } from "./SpeedView";
import { TaskBar } from "./TaskBar";
import { tasksOf } from "./tasks";

/** The first time that a project is opened, its code has to be read. */
const Reading = () => <main className="message"><p role="status">Reading your code. Only the first time takes a few seconds.</p></main>;

/** Files are only asked for when somebody looks for one. */
function Search(props: Omit<ComponentProps<typeof Palette>, "files">) {
  return <Palette {...props} files={useCode("modules").graph} />;
}

function Files({ block, onStarted }: { block: string | undefined; onStarted: (run: Run) => void }) {
  const { graph, error } = useCode("modules");
  if (graph) return <FilesView graph={graph} block={block} onStarted={onStarted} />;
  return error ? <main className="message"><h1>Could not read the code</h1><pre>{error}</pre></main> : <Reading />;
}

export function App() {
  const { repo = "", graph, error } = useCode("architecture");
  const route = useRoute();
  const features = useFeatures();
  const { runs, error: runsError, replace, remove } = useRuns();

  const tasks = useMemo(() => runs && features.features && tasksOf(runs, features.features), [runs, features.features]);
  const news = useNews(tasks, repo);

  const run = route.type === "run" ? runs?.find((run) => run.id === route.id) : undefined;
  const [isSearching, setIsSearching] = useState(false);
  useEffect(() => {
    const press = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== "k" || !(event.ctrlKey || event.metaKey)) return;
      event.preventDefault();
      setIsSearching(true);
    };
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  }, []);
  const needsGraph = (route.type === "repo" && route.view === "architecture") || route.type === "design" || run !== undefined;
  const started = (run: Run) => { replace(run); go({ type: "run", id: run.id }); };
  return (
    <>
      <Sidebar repo={repo} route={route} onSearch={() => setIsSearching(true)} />
      {isSearching && <Search graph={graph} tasks={tasks} onClose={() => setIsSearching(false)} />}
      <TaskBar tasks={tasks} news={news} selected={route.type === "design" || route.type === "attempts" ? route.id : tasks?.find(({ id }) => id === run?.attempt?.group)?.id ?? run?.id} error={runsError} />
      {route.type === "home" && <Home graph={graph} tasks={tasks} store={features} onStarted={started} />}
      {needsGraph && !graph && (error ? <main className="message"><h1>Could not read the code</h1><pre>{error}</pre></main> : <Reading />)}
      {graph && route.type === "repo" && route.view === "architecture" && <ArchitectureView graph={graph} block={route.block} isTour={route.isTour ?? false} isExample={route.isExample ?? false} ask={route.ask} onStarted={started} />}
      {route.type === "repo" && route.view === "modules" && <Files block={route.block} onStarted={started} />}
      {graph && route.type === "design" && <DesignView graph={graph} runs={runs ?? []} store={features} id={route.id} />}
      {route.type === "pulls" && <ReviewStart runs={runs ?? []} onStarted={started} />}
      {route.type === "speed" && <SpeedView onStarted={started} />}
      {route.type === "net" && <NetView onStarted={started} />}
      {route.type === "promises" && <PromisesView onStarted={started} />}
      {route.type === "rules" && <RulesView onStarted={started} />}
      {route.type === "attempts" && runs && <AttemptsView key={String(route.isNumber)} runs={runs} id={route.id} isNumber={route.isNumber ?? false} onStarted={(started) => { started.forEach(replace); const group = started[0]?.attempt?.group; if (group) go({ type: "attempts", id: group }); }} onChange={replace} />}
      {route.type === "setup" && <Setup />}
      {graph && run && <RunView key={run.id} run={run} runs={runs ?? []} repoGraph={graph} onChange={replace} onDeleted={(id) => { remove(id); go({ type: "pulls" }); }} />}
      {route.type === "run" && !run && (
        <main className="message"><p>{runs ? "There is no run at this address." : "Reading the runs…"}</p></main>
      )}
    </>
  );
}
