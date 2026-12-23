import { Intro } from "./Intro";
import { useEffect, useState } from "react";
import { draftSetup, fetchGallery, fetchSetup, saveSetup, type SetupFacts, type Trial, trySetup } from "./api";
import { Icon } from "./Icons";
import { Prose } from "./Prose";
import { type Works, worksIn } from "./works";

type Work = "reading" | "drafting" | "trying" | "saving";
const WORDS: Record<Work, string> = {
  reading: "Reading the file…",
  drafting: "Claude reads the repo and writes the file. This takes about a minute.",
  trying: "Installing what the last commit needs and starting the app. The first time can take minutes.",
  saving: "Saving…",
};

function Works({ all, isIdle, onDraft }: { all: Works[]; isIdle: boolean; onDraft: (problem: string) => void }) {
  return (
    <ul className="works">{all.map(({ title, note, isGood, ask }) => (
      <li key={title} data-good={isGood}>
        <Icon name={isGood ? "done" : "reached"} />
        <span><b>{title}</b><small>{note}</small></span>
        {ask && <button className="action" disabled={!isIdle} onClick={() => onDraft(ask)}>Let Claude add it, up to $2</button>}
      </li>
    ))}</ul>
  );
}

export function Setup() {
  const [facts, setFacts] = useState<SetupFacts>();
  const [pictures, setPictures] = useState(0);
  const [toml, setToml] = useState("");
  const [saved, setSaved] = useState("");
  const [notes, setNotes] = useState<string[]>([]);
  const [work, setWork] = useState<Work | undefined>("reading");
  const [problem, setProblem] = useState<{ of: Work; text: string }>();
  const [trial, setTrial] = useState<Trial>();
  const [message, setMessage] = useState<string>();

  function run<T>(kind: Work, promise: Promise<T>, done: (value: T) => void) {
    setWork(kind);
    setMessage(undefined);
    promise.then((value) => { setProblem(undefined); done(value); }, (reason: Error) => setProblem({ of: kind, text: reason.message }))
      .finally(() => setWork(undefined));
  }
  const read = () => fetchSetup().then((facts) => { setFacts(facts); return facts; });
  useEffect(() => run("reading", read(), ({ toml, problem }) => { setToml(toml); setSaved(toml); if (problem) setProblem({ of: "trying", text: problem }); }), []);
  useEffect(() => { fetchGallery().then(({ pictures }) => setPictures(Object.keys(pictures ?? {}).length), () => { /* Then nothing is said about pictures. */ }); }, []);

  const failed = problem?.of === "trying" ? problem.text : "";
  const isIdle = work === undefined;
  const draft = (problem: string) => {
    setTrial(undefined);
    run("drafting", draftSetup(toml, problem), (draft) => { setToml(draft.toml); setNotes(draft.notes); setMessage(`Written for $${draft.cost_usd.toFixed(2)}. Read it, then try it.`); });
  };
  const canStart = facts !== undefined && facts.services.length > 0;
  const isChanged = toml !== saved;
  const isProven = pictures > 0 || (trial !== undefined && !isChanged);
  return (
    <main className="page">
      <Intro scene="setup" isShort={canStart} title={!canStart ? "Bring your app to life" : isProven ? "fastproj can start your app" : "fastproj knows how your app starts"} steps={[["Claude reads your code", "And writes down how the app starts. It stops at $2, and usually costs far less."], ["You try it", "It starts in a closed sandbox. A picture shows whether it works."], ["You save it", "As fastproj.toml in your project."]]}>
        {canStart && isProven ? "That is why you see real screens on the map, live pages, demos of what agents build, and how fast pages are." : "With this, fastproj can start your app. Then you see real screens on the map, live pages, demos of what agents build, and how fast pages are."}
      </Intro>
      {canStart && <>
        <h2>What it can do with your app</h2>
        <Works all={worksIn(facts, pictures, isChanged ? undefined : trial?.path)} isIdle={isIdle} onDraft={draft} />
      </>}
      {facts && <p className="row">
        {!toml.trim() && <button className="action primary" disabled={!isIdle} onClick={() => draft("")}>Let Claude write it, up to $2</button>}
        {toml.trim() && <button className={isChanged ? "action primary" : "action"} disabled={!isIdle} onClick={() => { setTrial(undefined); run("trying", trySetup(toml), setTrial); }}>{isChanged ? "Try it" : "Start it now to be sure"}</button>}
        {isChanged && toml.trim() && <button className="action" disabled={!isIdle} onClick={() => run("saving", saveSetup(toml).then(read), () => {
          setSaved(toml);
          setMessage("Saved in your project. Commit it, because agents begin with your last commit.");
        })}>Save to the project</button>}
        {failed && <button className="action" disabled={!isIdle} onClick={() => draft(failed)}>Let Claude fix it, up to $2</button>}
        {toml.trim() && <span className="quiet">It runs in the sandbox. The first time, it downloads what the file names.</span>}
      </p>}
      {work && <p role="status">{WORDS[work]}</p>}
      {message && <p role="status">{message}</p>}
      {trial && <>
        <h2>It works</h2>
        <p>The app started, and its first page is {trial.path}.</p>
        <img className="shot" src={trial.picture} alt={`The app at ${trial.path}`} />
      </>}
      {problem && <><h2>It does not work yet</h2><pre role="alert" className="log">{problem.text}</pre></>}
      {notes.length > 0 && <><h2>Please check</h2><ul className="todo">{notes.map((note) => <li key={note}><Prose text={note} /></li>)}</ul></>}
      {facts && <details className="group" open={isChanged || (toml.trim() !== "" && !canStart) || undefined}>
        <summary><b>{toml.trim() ? "The file behind this" : "Or write it yourself"}</b> <span className="quiet">fastproj.toml</span></summary>
        <label className="config"><span className="quiet">Says how your app starts, and what it needs.</span>
          <textarea spellCheck={false} aria-label="fastproj.toml" rows={Math.max(12, toml.split("\n").length + 1)} value={toml} onChange={(event) => { setToml(event.target.value); setTrial(undefined); }} />
        </label>
        {toml.trim() && !failed && <button className="action" disabled={!isIdle} onClick={() => draft("")}>Let Claude improve it, up to $2</button>}
      </details>}
    </main>
  );
}
