import { Intro } from "./Intro";
import { Fragment, useEffect, useMemo, useState } from "react";
import { useCode } from "./code";
import { type Compared, fetchSpeed, measureSpeed, type PageSpeed, type Run, type SpeedHistory, stopSpeed } from "./api";
import { ms, verdict } from "./Numbers";
import { poll } from "./poll";
import { go } from "./route";
import { SpeedChart } from "./SpeedChart";
import { blamed, codeChange, dotsOf, feelOf, nowOf, type PageNow, waitsFor } from "./speeds";
import { ago } from "./ago";
import { TaskForm } from "./TaskForm";
import { weightsOf } from "./weights";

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
  return history.compared.length > 0 || Object.keys(history.points).length > 1 ? <details><summary>Measure more pages or commits</summary>{form}</details> : form;
}

const MOST_NOW = 12;

function goalOf({ page, speed }: PageNow) {
  const wait = waitsFor(speed);
  const requests = Object.entries(speed.requests).sort((a, b) => b[1] - a[1]).slice(0, 5).map(([path, time]) => `- ${path}: ${ms(time)}`).join("\n");
  return `Make the page ${page} show its main content sooner. It takes ${ms(speed.shown)} today, measured in development mode.${requests ? `\n\nIt makes these requests:\n${requests}` : ""}\n\n${wait ? `It waits for ${wait.path} for much of that time, so begin there.` : "Its requests are quick, so look at what the page does before and after them: work that blocks it, code it loads but does not need at once, and requests that wait for each other."} Find the real cause before you change anything. What people see and can do must stay the same.`;
}

/** Every page with its newest number, so that there is an answer before anything is asked. */
function Now({ history, onStarted, onError }: { history: SpeedHistory; onStarted: (run: Run) => void; onError: (reason: Error) => void }) {
  const [asking, setAsking] = useState<string>();
  const now = nowOf(history);
  const most = Math.max(...now.map(({ speed }) => speed.range[1]), 1);
  const missing = history.pages.filter((page) => !now.some((known) => known.page === page));
  const last = history.commits.at(-1);
  const elsewhere = missing.filter((page) => { const loaded = last && history.points[last.id]?.pages[page]; return loaded?.result === "failed"; });
  const unknown = missing.length - elsewhere.length;
  const [slowest] = now;
  return (
    <section>
      <div className="row"><h2>Your pages today</h2>{history.can_run && history.doing === null && <button className={`action${now.length === 0 || unknown > 0 ? " primary" : ""}`} onClick={() => void measureSpeed(history.pages.slice(0, MOST_NOW), 1).catch(onError)}>{now.length === 0 ? "Measure my pages" : "Measure them all now"}</button>}</div>
      {slowest && <p className="quiet">{feelOf(slowest.speed.shown) === "fast" ? `All of them feel fast. The slowest is ${slowest.page}.` : `${slowest.page} is the slowest, and people notice it.`} The time until the main content shows, and the thin line goes from the fastest load to the slowest. A task measures while its tests need the computer too, so its numbers are higher.</p>}
      {now.length === 0 && <p className="quiet">fastproj starts your last commit, opens every page a few times and puts the slowest on top. It is free.</p>}
      <ol className="now">{now.map((it) => {
        const { page, speed, at, task, behind } = it;
        const wait = waitsFor(speed);
        return (
          <li key={page} data-feel={feelOf(speed.shown)}>
            <b>{page}</b>
            <span className="bar-of" aria-hidden="true"><i style={{ width: `${(speed.shown / most) * 100}%` }} /><u style={{ left: `${(speed.range[0] / most) * 100}%`, width: `${((speed.range[1] - speed.range[0]) / most) * 100}%` }} /></span>
            <strong>{ms(speed.shown)}</strong>
            {asking !== page && <button className="action" aria-label={`Make ${page} faster`} onClick={() => setAsking(page)}>Make it faster</button>}
            <small>{wait ? `Waits ${ms(wait.ms)} for ${wait.path}. ` : ""}{task ? `Measured ${ago(at)}, while “${task}” was checked` : behind === 0 ? "Measured in your last commit" : `Measured ${behind} ${behind === 1 ? "commit" : "commits"} ago`}</small>
            {asking === page && <TaskForm title={`Make ${page} faster`} goal={goalOf(it)} onStarted={onStarted} onCancel={() => setAsking(undefined)} />}
          </li>
        );
      })}</ol>
      {unknown > 0 && now.length > 0 && <p className="quiet">{unknown === 1 ? "One more page was" : `${unknown} more pages were`} never measured: {missing.filter((page) => !elsewhere.includes(page)).slice(0, 6).join(", ")}.</p>}
      {elsewhere.length > 0 && <p className="quiet">Could not be measured, often because they are for people who are not signed in: {elsewhere.join(", ")}.</p>}
    </section>
  );
}

/** An address goes on the next line after a slash, and not in the middle of a word. */
const breakable = (address: string) => address.split(/(?<=\/)/).map((part, index) => <Fragment key={index}>{part}<wbr /></Fragment>);

const FIRST_WEIGHTS = 6;
/** Something to go on before anything was measured. */
function Weights() {
  const { graph } = useCode("architecture");
  const [showsAll, setShowsAll] = useState(false);
  const weights = useMemo(() => (graph ? weightsOf(graph) : []), [graph]);
  const most = weights[0]?.asks.length ?? 0;
  if (most === 0) return null;
  return (
    <section>
      <h2>Pages that ask for the most</h2>
      <p className="quiet">Read from your code, so this is not a time. A page that makes many requests often shows late. What only a window such as a dialog asks for is not counted. Other requests that wait for a click can be among them.</p>
      <ol className="now weights">{(showsAll ? weights : weights.slice(0, FIRST_WEIGHTS)).map(({ id, page, asks, later, tables }) => (
        <li key={id}>
          <b>{breakable(page)}</b>
          <span className="bar-of" aria-hidden="true"><i style={{ width: `${(asks.length / most) * 100}%` }} /></span>
          <strong>{asks.length}</strong>
          <button className="action" aria-label={`Show ${page} on the map`} onClick={() => go({ type: "repo", view: "architecture", block: id })}>Show it</button>
          <small>{tables > 0 && `Reads ${tables} ${tables === 1 ? "table" : "tables"}. `}{asks.slice(0, 3).map((ask) => ask.replace("GET ", "")).join(", ")}{asks.length > 3 && ` and ${asks.length - 3} more`}{later.length > 0 && `. ${later.length} more once a dialog is opened`}</small>
        </li>
      ))}</ol>
      {!showsAll && weights.length > FIRST_WEIGHTS && <button className="action" onClick={() => setShowsAll(true)}>Show {weights.length - FIRST_WEIGHTS} more</button>}
    </section>
  );
}

/** How fast the pages are, how fast they were in earlier commits, and which commit changed that. */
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
      <Intro scene="speed" isShort={history !== undefined && nowOf(history).length > 0} title="Which page is slow, and since when" steps={[["Every page is measured", "In a real browser, a few times each. Checking a task does it as well."], ["fastproj goes back", "It starts your app as it was in earlier commits, until it knows which one changed something."], ["An agent repairs it", "It gets the numbers, and the result is measured again."]]}>
        How long people wait for each page of your app, and which commit changed that.
      </Intro>
      {error && <pre role="alert">{error}</pre>}
      {!history && !error && <p role="status">Reading the history…</p>}
      {history?.problem && <pre role="alert">{history.problem}</pre>}
      {history && !history.can_run && <p>To measure how long people wait, fastproj has to know how to start your app. <button className="action primary" onClick={() => go({ type: "setup" })}>Go to Setup</button></p>}
      {history?.can_run && history.pages.length === 0 && <p className="quiet">There is no page that opens without a value in its address.</p>}
      {history && history.doing !== null && (
        <div className="panel-offer" role="status">
          <p><b>{history.doing}…</b></p>
          <p className="quiet">The app is installed and started on its own copy. You can leave this page.</p>
          <button className="action" onClick={() => void stopSpeed().catch(fail)}>Stop after this one</button>
        </div>
      )}
      {history && history.pages.length > 0 && (history.can_run || nowOf(history).length > 0) && <Now history={history} onStarted={onStarted} onError={fail} />}
      {history && nowOf(history).length === 0 && <Weights />}
      {history?.can_run && history.pages.length > 0 && history.doing === null && <>
        <h2>Find what made a page slower</h2>
        <Search history={history} onError={fail} />
      </>}
      {history && measured.some(({ dots }) => dots.length > 1) && <>
        <h2>What changed the speed</h2>
        {changes.length === 0
          ? <p className="quiet">{history.doing === null ? "No commit that was measured made a clear difference." : "Nothing is certain yet."}</p>
          : <ul className="requests changes">{changes.map((compared) => <Change key={`${compared.from} ${compared.to}`} history={history} compared={compared} onStarted={onStarted} />)}</ul>}
        {measured.filter(({ dots }) => dots.length > 1).map(({ page, dots }) => (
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
      {history && <p className="quiet elsewhere">Something else is slow, such as a command or a build? <button className="link" onClick={() => go({ type: "attempts", id: undefined, isNumber: true })}>Let an agent improve any number, round after round</button></p>}
      {history && broken.length > 0 && <details><summary>{broken.length === 1 ? "One commit does" : `${broken.length} commits do`} not start with your fastproj.toml of today</summary>{broken.map(({ id, subject }) => <section key={id}><p><b>{subject}</b></p><pre>{history.points[id]?.problem}</pre></section>)}</details>}
    </main>
  );
}
