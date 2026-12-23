import { Intro } from "./Intro";
import { NetTabs } from "./NetTabs";
import { type FormEvent, useEffect, useState } from "react";
import { declinePromise, fetchPromises, findPromises, getProver, type Known, type PromisesReply, provePromises, type Run, stopPromises } from "./api";
import { poll } from "./poll";
import { PromiseItem } from "./PromiseItem";
import { inOrder, isWeak, standingOf } from "./promises";
import { Source } from "./Source";
import { TaskForm } from "./TaskForm";

const BUSY_MS = 1000;
const IDLE_MS = 5000;
const short = (says: string) => (says.length > 60 ? `${says.slice(0, 57)}…` : says);

type Order = { title: string; goal: string; promises: string[] };

/** What an agent should do about a promise that is not in order. */
function orderFor({ says, harm, proof, location, about }: Known): Order | undefined {
  if (!proof || proof.verdict === "no-prover" || (proof.verdict === "proven" && !isWeak(proof))) return undefined;
  const places = about.map((part) => `- ${part.name} in ${part.location.file}:${part.location.line}`).join("\n");
  const text = `"${says}"${harm ? ` ${harm}` : ""}\n\nThe proof is in ${location.file}:${location.line}. It is about:\n${places}`;
  if (proof.verdict === "broken") return { title: `Keep the promise: ${short(says)}`, promises: [says], goal: `This promise is not true today:\n\n${text}\n\nIt is not true for ${proof.example ?? "some input"}. ${proof.detail}\n\nCorrect the code so that it is always true. Do not change what is promised. Write a test for that input as well.` };
  if (proof.verdict === "proven") return { title: `Say more about: ${short(says)}`, promises: [says], goal: `This promise is proven, but it was still proven after every small mistake that was made in the code, so it says next to nothing:\n\n${text}\n\nMake its conditions say exactly what the sentence says.` };
  return { title: `Prove: ${short(says)}`, promises: [says], goal: `The prover could not decide whether this is true:\n\n${text}\n\nIt said:\n${proof.detail}\n\nFind out whether it is true. If it is not, correct the code. If it is, make the code or the proof simpler, so that the prover can follow it. Do not make the promise weaker.` };
}

function Item({ known, isBusy, onAct, onStarted }: { known: Known; isBusy: boolean; onAct: (work: Promise<unknown>) => void; onStarted: (run: Run) => void }) {
  const [isAsking, setIsAsking] = useState(false);
  const order = known.is_current ? orderFor(known) : undefined;
  return (
    <PromiseItem known={known}>
      <button className="action" disabled={isBusy} aria-label={`Check again: ${known.says}`} onClick={() => onAct(provePromises([known.id]))}>{known.proof ? "Check again" : "Check"}</button>
      {order && !isAsking && <button className="action" onClick={() => setIsAsking(true)}>Let an agent fix it</button>}
      {order && isAsking && <TaskForm {...order} onStarted={onStarted} onCancel={() => setIsAsking(false)} />}
    </PromiseItem>
  );
}

function Ideas({ reply, isBusy, onAct, onStarted }: { reply: PromisesReply; isBusy: boolean; onAct: (work: Promise<unknown>) => void; onStarted: (run: Run) => void }) {
  const [asking, setAsking] = useState<string>();
  const wasAsked = reply.ideas_usd > 0;
  return (
    <section>
      <h2>Worth proving</h2>
      <p className="quiet">{reply.ideas.length > 0 ? "Claude found these in your code. Nobody has checked yet whether they are true." : wasAsked ? "There is nothing left that Claude suggested." : "Claude can read your code and look for what must never go wrong, such as money, limits, dates and permissions."}</p>
      {reply.ideas.length > 0 && <ul className="requests">{reply.ideas.map(({ says, harm, file, function: name, needs_work }) => (
        <li key={says}>
          <div className="row">
            <span><b>{says}</b><small>{harm}</small><small>{name} in {file}{needs_work && ". The logic first moves into a function of its own"}</small></span>
            <span className="row"><button className="action plain" aria-label={`Do not suggest again: ${says}`} disabled={isBusy} onClick={() => onAct(declinePromise(says))}>Not needed</button><button className="action" aria-label={`Prove: ${says}`} onClick={() => setAsking(says)}>Prove it</button></span>
          </div>
          {asking === says && <TaskForm title={`Prove: ${short(says)}`} promises={[says]} goal={`Prove this about ${name} in ${file}:\n\n"${says}" ${harm}\n\n${needs_work ? "The logic is part of a larger function. First move it into a small function without side effects, and use that function there. What the app does must stay the same.\n\n" : ""}If it is not true today, correct the code, and say for which input it was wrong.`} onStarted={onStarted} onCancel={() => setAsking(undefined)} />}
        </li>
      ))}</ul>}
      <p><button className="action" disabled={isBusy} onClick={() => onAct(findPromises())}>{wasAsked ? "Look again" : "Let Claude look"}</button> <small className="quiet">Costs up to $1.</small></p>
    </section>
  );
}

const EXAMPLES: [RegExp, string][] = [[/convert|currency|cents|round/i, "Converting an amount never makes a positive amount negative."], [/day|date|period|interval|expir/i, "The number of days is never negative."], [/limit|quota|usage|remaining/i, "What remains is never more than the limit."], [/discount|price|total|fee|tax|commission/i, "The total is never negative."]];
type Candidate = PromisesReply["candidates"][number];

/** Functions that only calculate with money, time or limits. Finding them is free. */
function Candidates({ all, onStarted }: { all: Candidate[]; onStarted: (run: Run) => void }) {
  const [open, setOpen] = useState<Candidate>();
  if (all.length === 0) return null;
  return (
    <section>
      <h2>Start with one of these</h2>
      <p className="quiet">They calculate with money, time or limits, and touch nothing else. A test tries a few values here, and a proof tries all.</p>
      <ul className="requests">{all.map((it) => (
        <li key={`${it.location.file} ${it.name}`}>
          <div className="row">
            <span><b>{it.name}</b><small>{it.location.file}:{it.location.line}</small></span>
            <button className="action" aria-expanded={open === it} aria-label={`Say what must be true about ${it.name}`} onClick={() => setOpen(open === it ? undefined : it)}>{open === it ? "Close" : "Say what must be true"}</button>
          </div>
          {open === it && <><Source title="What it does today" location={it.location} end={it.end} /><Sentence about={it} onStarted={onStarted} /></>}
        </li>
      ))}</ul>
    </section>
  );
}

function Sentence({ about, onStarted }: { about?: Candidate; onStarted: (run: Run) => void }) {
  const [says, setSays] = useState("");
  const [isAsking, setIsAsking] = useState(false);
  const submit = (event: FormEvent) => { event.preventDefault(); setIsAsking(true); };
  const example = (about && EXAMPLES.find(([words]) => words.test(about.name))?.[1]) ?? "A discount never makes a price negative.";
  const place = about ? `It is about ${about.name} in ${about.location.file}:${about.location.line}.` : "Find the code that decides it.";
  return (
    <>
      {isAsking
        ? <TaskForm title={`Prove: ${short(says.trim())}`} promises={[says.trim()]} goal={`Prove this about the code: "${says.trim()}"\n\n${place} If it is not true today, correct the code, and say for which input it was wrong.`} onStarted={onStarted} onCancel={() => setIsAsking(false)} />
        : <form onSubmit={submit}>
          <label className="field">One sentence that must always be true<input required value={says} placeholder={example} onChange={(event) => setSays(event.target.value)} /></label>
          <p className="quiet">It has to be about logic. A prover cannot follow databases, requests or what a screen shows.</p>
          <button className="action primary" disabled={!says.trim()}>Let an agent prove it</button>
        </form>}
    </>
  );
}

const size = (megabytes: number) => (megabytes >= 1000 ? `${(megabytes / 1000).toFixed(1)} GB` : `${megabytes} MB`);

/** What is true for every input, and what is not. */
export function PromisesView({ onStarted }: { onStarted: (run: Run) => void }) {
  const [reply, setReply] = useState<PromisesReply>();
  const [error, setError] = useState<string>();
  const [round, setRound] = useState(0);
  const isBusy = reply?.doing != null;
  useEffect(() => poll(fetchPromises, (reply) => { setReply(reply); setError(undefined); }, (reason) => setError(reason.message), isBusy ? BUSY_MS : IDLE_MS), [round, isBusy]);
  const act = (work: Promise<unknown>) => { work.then(() => setRound((round) => round + 1), (reason: Error) => setError(reason.message)); };
  const promises = reply?.promises ?? [];
  const left = promises.filter((known) => standingOf(known.proof, known.is_current).standing === "unknown").length;
  const missing = reply?.provers.filter((tool) => !tool.is_ready && promises.some((promise) => promise.prover === tool.prover)) ?? [];
  const proven = promises.filter((known) => standingOf(known.proof, known.is_current).standing === "proven").length;
  return (
    <main className="page">
      <NetTabs at="promises" />
      <Intro scene="proofs" title="True for every input" steps={[["Say what must hold", "Such as: a discount never makes a price negative. Claude can suggest some."], ["An agent writes the proof", "In your own code, next to what it is about."], ["It stays true", "Every later change is checked again. When it breaks, you see the input that breaks it."]]}>
        A test tries a few examples. A proof uses mathematics to check every possible one. Worth it for money, limits, dates and permissions.
      </Intro>
      {error && <pre role="alert">{error}</pre>}
      {!reply && !error && <p role="status">Reading the code…</p>}
      {reply?.problem && <pre role="alert">{reply.problem}</pre>}
      {isBusy && <div className="row left"><p role="status">{reply?.doing}…</p><button className="action" onClick={() => act(stopPromises())}>Stop</button></div>}
      {reply && promises.length === 0 && <p className="quiet">Nothing is proven about this code yet. {reply.candidates.length > 0 ? "Choose a function below, and say in one sentence what must always be true." : "Let Claude find something worth proving, or write a sentence of your own."}</p>}
      {promises.length > 0 && <>
        <h2>{proven} of {promises.length} proven</h2>
        {missing.length > 0
          ? <p>{missing.map((tool) => <button key={tool.prover} className="action primary" disabled={isBusy} onClick={() => act(getProver(tool.prover))}>Get {tool.name} for {tool.language}{tool.megabytes !== null && `, ${size(tool.megabytes)}`}</button>)}</p>
          : left > 0 && <p><button className="action primary" disabled={isBusy} onClick={() => act(provePromises([]))}>{left === promises.length ? "Check them all" : `Check ${left} of them`}</button></p>}
        <ul className="requests">{inOrder(promises).map((known) => <Item key={known.id} known={known} isBusy={isBusy} onAct={act} onStarted={onStarted} />)}</ul>
      </>}
      {reply && <Candidates all={reply.candidates.filter(({ name }) => !promises.some(({ about }) => about.some((part) => part.name === name)))} onStarted={onStarted} />}
      {reply && <Ideas reply={reply} isBusy={isBusy} onAct={act} onStarted={onStarted} />}
      {reply && <section><h2>Or say it yourself</h2><Sentence onStarted={onStarted} /></section>}
      {reply && <section>
        <h2>The programs that check proofs</h2>
        <p className="quiet">You need one only for the language you prove something in. fastproj keeps them in a folder of its own, so nothing else on your computer changes.</p>
        <ul className="requests">{reply.provers.map(({ prover, name, language, is_ready, megabytes }) => (
          <li key={prover} className="row">
            <span><b>{language}</b><small>{megabytes === null && !is_ready ? "A language made for proofs. It takes hours to build, so fastproj uses it once you have built it and installed Bazel" : name}</small></span>
            {is_ready ? <span className="verdict" data-standing="unknown">Ready</span> : megabytes !== null && <button className="action" aria-label={`Get ${name}`} disabled={isBusy} onClick={() => act(getProver(prover))}>Get it, {size(megabytes)}</button>}
          </li>
        ))}</ul>
      </section>}
    </main>
  );
}
