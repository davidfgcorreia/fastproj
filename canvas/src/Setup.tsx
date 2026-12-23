import { Intro } from "./Intro";
import { useEffect, useState } from "react";
import { draftSetup, fetchSetup, saveSetup, type Trial, trySetup } from "./api";
import { Prose } from "./Prose";

type Work = "reading" | "drafting" | "trying" | "saving";
const WORDS: Record<Work, string> = {
  reading: "Reading the file…",
  drafting: "Claude reads the repo and writes the file. This takes about a minute.",
  trying: "Installing what the last commit needs and starting the app. The first time can take minutes.",
  saving: "Saving…",
};

export function Setup() {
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
  useEffect(() => run("reading", fetchSetup(), ({ toml }) => { setToml(toml); setSaved(toml); }), []);

  const failed = problem?.of === "trying" ? problem.text : "";
  const isIdle = work === undefined;
  const draft = (problem: string) => {
    setTrial(undefined);
    run("drafting", draftSetup(toml, problem), (draft) => { setToml(draft.toml); setNotes(draft.notes); setMessage(`Written for $${draft.cost_usd.toFixed(2)}. Read it, then try it.`); });
  };
  const hasNoWayIn = toml.includes("[[services]]") && !toml.includes("[[sign_in]]");
  return (
    <main className="page">
      <Intro scene="setup" title="Bring your app to life" steps={[["Claude reads your code", "And writes down how the app starts. It stops at $2, and usually costs far less."], ["You try it", "It starts in a closed sandbox. A picture shows whether it works."], ["You save it", "As fastproj.toml in your project."]]}>
        With this, fastproj can start your app. Then you see real screens on the map, live pages, demos of what agents build, and how fast pages are.
      </Intro>
      <p className="row">
        <button className="action" disabled={!isIdle} onClick={() => draft(failed)}>{failed ? "Let Claude fix it, up to $2" : toml.trim() ? "Let Claude improve it, up to $2" : "Let Claude write it, up to $2"}</button>
        <button className="action" disabled={!isIdle || !toml.trim()} onClick={() => { setTrial(undefined); run("trying", trySetup(toml), setTrial); }}>Try it</button>
        <button className="action primary" disabled={!isIdle || !toml.trim() || toml === saved} onClick={() => run("saving", saveSetup(toml), () => {
          setSaved(toml);
          setMessage("Saved in your repo. Commit it, because runs start from your last commit.");
        })}>Save to the repo</button>
      </p>
      {hasNoWayIn && isIdle && (
        <div className="panel-offer">
          <p><b>Does your app ask to sign in?</b> This file does not say how. Without it, fastproj only sees the page where people sign in, and reviews have no pictures of the rest.</p>
          <button className="action" onClick={() => draft("The app starts, but its pages ask to sign in and the file has no [[sign_in]] steps. Add them, with a user that exists in the first data. Change nothing else.")}>Let Claude add it, up to $2</button>
        </div>
      )}
      <p className="quiet">Trying it runs these commands in the sandbox, and downloads and starts the container images it names.</p>
      {work && <p role="status">{WORDS[work]}</p>}
      {message && <p role="status">{message}</p>}
      {trial && <>
        <h2>It works</h2>
        <p>The app started, and its first page is {trial.path}.</p>
        <img className="shot" src={trial.picture} alt={`The app at ${trial.path}`} />
      </>}
      {problem && <><h2>It does not work yet</h2><pre role="alert" className="log">{problem.text}</pre></>}
      {notes.length > 0 && <><h2>Please check</h2><ul className="todo">{notes.map((note) => <li key={note}><Prose text={note} /></li>)}</ul></>}
      <label className="config"><h2>fastproj.toml</h2>
        <textarea spellCheck={false} rows={Math.max(12, toml.split("\n").length + 1)} value={toml} onChange={(event) => { setToml(event.target.value); setTrial(undefined); }} />
      </label>
    </main>
  );
}
