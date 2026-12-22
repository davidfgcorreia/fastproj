import { duration } from "./duration";
import type { PageSpeed, Report, Run, Speed } from "./api";

const ms = (value: number) => `${Math.round(value)} ms`;
const count = (value: number) => new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(value);

/** Loads differ by chance. A change only counts when the two ranges do not overlap. */
function verdict(before: Speed, after: Speed) {
  if (after.range[0] > before.range[1]) return { tone: "failed", text: "slower" };
  if (after.range[1] < before.range[0]) return { tone: "passed", text: "faster" };
  return { tone: "quiet", text: "no clear change" };
}

function Page({ page }: { page: PageSpeed }) {
  const { before, after } = page;
  const result = before && verdict(before, after);
  const requests = [...new Set([...Object.keys(before?.requests ?? {}), ...Object.keys(after.requests)])];
  return (
    <tbody>
      <tr>
        <th scope="row">{page.path}{result ? <small className={result.tone}>{result.text}</small> : <small>new page</small>}</th>
        <td>{before ? ms(before.shown) : "–"}</td>
        <td>{ms(after.shown)}</td>
      </tr>
      {requests.map((path) => (
        <tr key={path} className="request">
          <th scope="row">{path}</th>
          <td>{before?.requests[path] === undefined ? "–" : ms(before.requests[path])}</td>
          <td>{after.requests[path] === undefined ? "–" : ms(after.requests[path])}</td>
        </tr>
      ))}
    </tbody>
  );
}

export function Numbers({ run, report }: { run: Run; report: Report | null }) {
  const { effort } = run;
  return (
    <>
      <h3>Speed of the app</h3>
      {report === null && <p className="quiet">Measured after the checks.</p>}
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
      <h3>Work of the agent</h3>
      <dl>
        <dt>Cost</dt><dd>${effort.cost_usd.toFixed(2)} of ${run.options.budget_usd}</dd>
        <dt>Model</dt><dd>{effort.models.join(", ") || "–"}</dd>
        <dt>Time thinking and writing</dt><dd>{duration(effort.model_seconds)}</dd>
        <dt>Turns</dt><dd>{effort.turns}</dd>
        <dt>Sent back by checks</dt><dd>{effort.sent_back === 1 ? "once" : `${effort.sent_back} times`}</dd>
        <dt>Tokens read</dt><dd>{count(effort.input_tokens)}, of which {count(effort.cached_tokens)} from the cache</dd>
        <dt>Tokens written</dt><dd>{count(effort.output_tokens)}</dd>
      </dl>
    </>
  );
}
