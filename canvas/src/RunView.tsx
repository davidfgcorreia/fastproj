import { useMemo, useState } from "react";
import type { Graph, Run } from "./api";
import { Details } from "./Details";
import { Diff } from "./Diff";
import { GraphCanvas, type ShownGraph } from "./GraphCanvas";
import { useLivePages } from "./live";
import { RunPanel } from "./RunPanel";
import { isInProgress, useActivity, useResults, useReview } from "./runs";
import type { Selection } from "./selection";
import { visualOnly, without } from "./simplify";

export function RunView({ run, repoGraph, onChange }: { run: Run; repoGraph: Graph; onChange: (run: Run) => void }) {
  const [selection, setSelection] = useState<Selection>();
  const load = useReview(run);
  const activity = useActivity(run);
  const live = useLivePages(run.id, !isInProgress(run));
  const [results, setResults] = useResults(run);
  const findings = useMemo(() => results?.findings?.items.filter(({ status }) => status === "open") ?? [], [results]);
  const review = load.status === "loaded" ? load.review : undefined;
  const whole: ShownGraph | undefined = load.status === "unfinished" ? repoGraph : review;
  const graph = useMemo(() => whole && without(whole, visualOnly(whole)), [whole]);
  const files = review?.files;
  const diff = selection?.type === "file" ? files?.find((diff) => diff.file === selection.file) : undefined;

  return (
    <main>
      <section aria-label="Code graph">
        {load.status === "loading" && <p className="message">Reading the changes…</p>}
        {load.status === "failed" && (
          <div className="message"><h1>Could not read the changes</h1><pre role="alert">{load.message}</pre></div>
        )}
        {graph && (
          <GraphCanvas
            key={review ? "review" : "repo"} graph={graph} showKinds selection={selection}
            onSelect={setSelection} live={review && live} findings={findings}
          />
        )}
      </section>
      {/* Hidden rather than removed, so a half-written message and open check output survive a look at a diff. */}
      <aside hidden={selection !== undefined}>
        <RunPanel
          run={run} files={files} activity={activity} results={results} onResults={setResults} onChange={onChange}
          onOpenFile={(file) => setSelection({ type: "file", file })}
        />
      </aside>
      {selection && (
        <aside key={JSON.stringify(selection)}>
          <button className="action" onClick={() => setSelection(undefined)}>Back to run</button>
          {diff && <Diff diff={diff} findings={findings} />}
          {graph && selection.type !== "file" && (
            <Details selection={selection} graph={graph} code={{ type: "run", files: files ?? [], findings }} onSelect={setSelection} />
          )}
        </aside>
      )}
    </main>
  );
}
