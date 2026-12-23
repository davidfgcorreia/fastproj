import { Intro } from "./Intro";
import { useEffect, useState } from "react";
import { type Compared, fetchSpeed, measureSpeed, type PageSpeed, type Run, type SpeedHistory, stopSpeed } from "./api";
import { ms, verdict } from "./Numbers";
import { poll } from "./poll";
import { go } from "./route";
import { SpeedChart } from "./SpeedChart";
import { blamed, codeChange, dotsOf } from "./speeds";
import { TaskForm } from "./TaskForm";

const SPANS = [10, 30, 100];
const MOST_PAGES = 4;
const EVERY_MS = 2000;
const kilobytes = (bytes: number) => `${Math.round(bytes / 1000).toLocaleString("en")} kB`;
const short = (id: string) => id.slice(0, 7);
const dayOf = (at: number) => new Date(at * 1000).toLocaleDateString();

type Effect = { page: PageSpeed; tone: string; text: string; isWorse: boolean };

/** What a commit did to each page, without what stayed the same. */
const effectsOf = ({ pages }: Compared): Effect[] => pages.flatMap((page) => {
  const { before, after } = page;
  if (before.result !== "shown" || after.result !== "shown") return [];
  const speed = verdict(before, after);
  const code = codeChange(before.code ?? 0, after.code ?? 0);
  const isClear = speed?.text === "slower" || speed?.text === "faster";
  if (!isClear && code === undefined) return [];
  const parts = [
    ...(isClear ? [`${ms(before.shown)} → ${ms(after.shown)}, ${speed.text}`] : []),
    ...(code === undefined ? [] : [`loads ${kilobytes(before.code ?? 0)} → ${kilobytes(after.code ?? 0)} of code`]),
  ];
  const isWorse = isClear ? speed.text === "slower" : (code ?? 0) > 0;
  return [{ page, tone: isWorse ? "failed" : "passed", text: parts.join(" · "), isWorse }];
});

function Change({ history, compared, onStarted }: { history: SpeedHistory; compared: Compared; onStarted: (run: Run) => void }) {
  const [isAsking, setIsAsking] = useState(false);
  const effects = effectsOf(compared);
  const commits = blamed(history, compared);
  const last = commits.at(-1);
  if (effects.length === 0 || !last) return null;
  const worse = effects.filter(({ isWorse }) => isWorse);
  const list = commits.map(({ id, subject }) => `- ${short(id)} ${subject}`).join("\n");
  const goal = `${commits.length === 1 ? "This commit" : "One of these commits"} made pages slower:\n${list}\n\n${worse.map(({ page, text }) => `- ${page.path}: ${text}`).join("\n")}\n\nThe times were measured in development mode, from opening the page until its main content shows. Find out what in the change causes it, and fix the cause. Keep what the commit was made for.`;
  return (
    <li>
      <div className="row">
        <span><b>{commits.length === 1 ? last.subject : `One of ${commits.length} commits up to “${last.subject}”`}</b><small>{short(last.id)} · {dayOf(last.at)}{commits.length > 1 && " · the app does not start in those before it"}</small></span>
        {worse.length > 0 && !isAsking && <button className="action" onClick={() => setIsAsking(true)}>Let an agent fix it</button>}
      </div>
      <dl>{effects.map(({ page, tone, text }) => <div key={page.path}><dt>{page.path}</dt><dd className={tone}>{text}</dd></div>)}</dl>
      {isAsking && <TaskForm title={`Make ${worse.map(({ page }) => page.path).join(", ")} fast again`} goal={goal} onStarted={onStarted} onCancel={() => setIsAsking(false)} />}
    </li>
  );
}

function Search({ history, onError }: { history: SpeedHistory; onError: (reason: Error) => void }) {
  const [pages, setPages] = useState(() => {
    const known = history.pages.filter((page) => dotsOf(history, page).length > 0);
    return (known.length > 0 ? known : history.pages).slice(0, known.length > 0 ? MOST_PAGES : 2);
  });
  const [span, setSpan] = useState(SPANS[0] ?? 10);
  const toggle = (page: string) => setPages((old) => (old.includes(page) ? old.filter((other) => other !== page) : [...old, page]));
  if (history.doing !== null) return (
    <div className="panel-offer" role="status">
      <p><b>{history.doing}…</b></p>
      <p className="quiet">Each commit is installed and started on its own. You can leave this page.</p>
      <button className="action" onClick={() => void stopSpeed().catch(onError)}>Stop after this one</button>
    </div>
  );
  const form = (
    <form className="search-speed" onSubmit={(event) => { event.preventDefault(); void measureSpeed(pages, span).catch(onError); }}>
      <fieldset>
        <legend>Pages, at most {MOST_PAGES}</legend>
        <div className="choices">{history.pages.map((page) => (
          <label key={page}><input type="checkbox" checked={pages.includes(page)} disabled={!pages.includes(page) && pages.length >= MOST_PAGES} onChange={() => toggle(page)} />{page}</label>
        ))}</div>
      </fieldset>
      <fieldset>
        <legend>How far back</legend>
        <div className="choices">{SPANS.map((count) => <label key={count}><input type="radio" name="span" checked={span === count} onChange={() => setSpan(count)} />{count} commits</label>)}</div>
      </fieldset>
      <p className="row left"><button className="action primary" disabled={pages.length === 0}>Measure</button></p>
      <p className="quiet">fastproj measures a few commits, and then only goes into the parts where something changed. It never measures more than 14 at a time, and what it already knows is kept. Other work on this computer makes the numbers less exact.</p>
    </form>
  );
  return Object.keys(history.points).length > 0 ? <details><summary>Measure more pages or commits</summary>{form}</details> : form;
}

/** How fast the pages were in earlier commits, and which commit changed that. */
export function SpeedView({ onStarted }: { onStarted: (run: Run) => void }) {
  const [history, setHistory] = useState<SpeedHistory>();
  const [error, setError] = useState<string>();
  const fail = (reason: Error) => setError(reason.message);
  useEffect(() => poll(fetchSpeed, (history) => { setHistory(history); setError(undefined); }, fail, EVERY_MS), []);
  const measured = history?.pages.map((page) => ({ page, dots: dotsOf(history, page) })).filter(({ dots }) => dots.length > 0) ?? [];
  const place = (id: string) => history?.commits.findIndex((commit) => commit.id === id) ?? -1;
  const changes = history?.compared.filter((compared) => effectsOf(compared).length > 0).sort((a, b) => place(b.to) - place(a.to)) ?? [];
  const broken = history?.commits.filter(({ id }) => history.points[id]?.problem) ?? [];
  return (
    <main className="page">
      <Intro scene="speed" title="Find what made it slow" steps={[["Choose pages", "The ones people open most."], ["fastproj goes back", "It starts your app as it was in earlier commits and measures each page. Free, and it takes a few minutes."], ["The commit is named", "And an agent can undo the damage."]]}>
        See how long the pages of your app took to show in earlier commits, and which commit changed that.
      </Intro>
      {error && <pre role="alert">{error}</pre>}
      {!history && !error && <p role="status">Reading the history…</p>}
      {history?.problem && <pre role="alert">{history.problem}</pre>}
      {history && !history.can_run && <p>fastproj has to know how to start your app first. <button className="action" onClick={() => go({ type: "setup" })}>Go to Setup</button></p>}
      {history?.can_run && history.pages.length === 0 && <p className="quiet">There is no page that opens without a value in its address.</p>}
      {history?.can_run && history.pages.length > 0 && <Search history={history} onError={fail} />}
      {history && measured.length > 0 && <>
        <h2>What changed the speed</h2>
        {changes.length === 0
          ? <p className="quiet">{history.doing === null ? "No commit that was measured made a clear difference." : "Nothing is certain yet."}</p>
          : <ul className="requests changes">{changes.map((compared) => <Change key={`${compared.from} ${compared.to}`} history={history} compared={compared} onStarted={onStarted} />)}</ul>}
        {measured.map(({ page, dots }) => (
          <section key={page}>
            <h2>{page}</h2>
            <SpeedChart page={page} dots={dots} isLatest={dots.at(-1)?.place === history.commits.length - 1} />
            <details><summary>All numbers</summary>
              <table>
                <thead><tr><th scope="col">Commit</th><th scope="col">Shows after</th><th scope="col">Code it loads</th></tr></thead>
                <tbody>{dots.toReversed().map(({ id, subject, shown, code }) => <tr key={id}><th scope="row">{subject}<small className="quiet">{short(id)}</small></th><td>{ms(shown)}</td><td>{code > 0 ? kilobytes(code) : "–"}</td></tr>)}</tbody>
              </table>
            </details>
          </section>
        ))}
        <p className="quiet">Until the main content shows, median of 5 loads in development mode on this computer. Commits that only change texts are left out.</p>
      </>}
      {history && broken.length > 0 && <details><summary>{broken.length === 1 ? "One commit does" : `${broken.length} commits do`} not start with your fastproj.toml of today</summary>{broken.map(({ id, subject }) => <section key={id}><p><b>{subject}</b></p><pre>{history.points[id]?.problem}</pre></section>)}</details>}
    </main>
  );
}
