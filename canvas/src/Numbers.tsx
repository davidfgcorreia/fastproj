import { duration } from "./duration";
import type { Loaded, PageSpeed, Report, Run, Speed } from "./api";

export const ms = (value: number) => `${Math.round(value)} ms`;
const count = (value: number) => new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(value);

/** Nobody notices less, and a busy computer easily causes it. */
const NOTICEABLE_MS = 20;

/** The middle moved a lot, but the slowest and the fastest loads overlap. */
const isFarApart = ({ shown: one }: Speed, { shown: other }: Speed) => Math.abs(one - other) > 60 && Math.max(one, other) > 1.4 * Math.min(one, other);

/** Loads differ by chance. A change only counts when the two ranges are clearly apart. */
export function verdict(before: Loaded, after: Loaded) {
  if (after.result === "failed") return { tone: "failed", text: after.problem };
  if (after.result !== "shown") return undefined;
  switch (before.result) {
    case "absent": return { tone: "quiet", text: "new page" };
    case "unknown": return { tone: "quiet", text: "not measured before" };
    case "failed": return { tone: "quiet", text: `Before: ${before.problem}` };
    case "shown":
      if (after.range[0] >= before.range[1] + NOTICEABLE_MS) return { tone: "failed", text: "slower" };
      if (after.range[1] <= before.range[0] - NOTICEABLE_MS) return { tone: "passed", text: "faster" };
      return isFarApart(before, after) ? { tone: after.shown > before.shown ? "maybe" : "quiet", text: "maybe, the times differ too much to say" } : { tone: "quiet", text: "no clear change" };
  }
}

const speedOf = (loaded: Loaded): Speed | undefined => (loaded.result === "shown" ? loaded : undefined);

function Page({ page }: { page: PageSpeed }) {
  const [before, after] = [speedOf(page.before), speedOf(page.after)];
  const result = verdict(page.before, page.after);
  const paths = [...new Set([...Object.keys(before?.requests ?? {}), ...Object.keys(after?.requests ?? {})])];
  const time = (value: number | undefined) => (value === undefined ? "–" : ms(value));
  return (
    <tbody>
      <tr>
        <th scope="row">{page.path}{result && <small className={result.tone}>{result.text}</small>}</th>
        <td>{time(before?.shown)}</td>
        <td>{time(after?.shown)}</td>
      </tr>
      {paths.map((path) => (
        <tr key={path} className="request">
          <th scope="row">{path}</th>
          <td>{time(before?.requests[path])}</td>
          <td>{time(after?.requests[path])}</td>
        </tr>
      ))}
    </tbody>
  );
}

export function Speeds({ report }: { report: Report | null }) {
  return (
    <>
      <h3>Speed of the app</h3>
      {report === null && <p className="quiet">Not measured, because the run did not get that far.</p>}
      {report && report.pages.length > 0 && <>
        <table>
          <thead><tr><th scope="col">Page</th><th scope="col">Before</th><th scope="col">After</th></tr></thead>
          {report.pages.map((page) => <Page key={page.path} page={page} />)}
        </table>
        <p className="quiet">Until the main content shows, median of 5 loads in development mode on this computer.</p>
      </>}
      {report?.note && <p className="quiet">{report.note}</p>}
      {report && <>
        <h3>Size of the change</h3>
        <dl>
          <dt>Files</dt><dd>{report.code.files}</dd>
          <dt>Lines added</dt><dd>{report.code.added}, of which {report.code.added_in_tests} in tests</dd>
          <dt>Lines removed</dt><dd>{report.code.removed}</dd>
        </dl>
      </>}
    </>
  );
}

export function Effort({ run, reviewCost }: { run: Run; reviewCost: number | undefined }) {
  const { effort } = run;
  return (
    <>
      <h3>Work of the agent</h3>
      <dl>
        <dt>Cost</dt><dd>${effort.cost_usd.toFixed(2)}{effort.is_partial && " and what the stopped turn cost"}</dd>
        {reviewCost !== undefined && <><dt>Cost of the review</dt><dd>${reviewCost.toFixed(2)}</dd></>}
        <dt>Limit</dt><dd>${run.options.budget_usd}</dd>
        <dt>Model</dt><dd>{effort.models.join(", ") || "–"}</dd>
        <dt>Time thinking and writing</dt><dd>{duration(effort.model_seconds)}{effort.is_partial && " and the stopped turn"}</dd>
        <dt>Turns</dt><dd>{effort.turns}</dd>
        <dt>Sent back by checks</dt><dd>{effort.sent_back === 1 ? "once" : `${effort.sent_back} times`}</dd>
        <dt>Tokens read</dt><dd>{count(effort.input_tokens)}, of which {count(effort.cached_tokens)} from the cache</dd>
        <dt>Tokens written</dt><dd>{count(effort.output_tokens)}</dd>
      </dl>
    </>
  );
}
