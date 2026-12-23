import { type ReactNode, useEffect, useState } from "react";
import { fetchPromises, type Known, type Promised, type Proof, type Proven } from "./api";
import { Icon } from "./Icons";
import { about, inOrder, type Standing, standingOf } from "./promises";
import { go } from "./route";
import { Source } from "./Source";

const NAMES = { crosshair: "CrossHair", kani: "Kani", dafny: "Dafny", rattle: "Rattle" };
const ICONS = { proven: "proven", broken: "problem", open: "untested", unknown: "untested" } as const satisfies Record<Standing, string>;

export function Verdict({ proof, isCurrent }: { proof: Proof | null; isCurrent: boolean }) {
  const { standing, words } = standingOf(proof, isCurrent);
  return <span className="verdict" data-standing={standing}><Icon name={ICONS[standing]} />{words}</span>;
}

/** Why the prover says what it says. */
export function Reasons({ promise, proof, limits }: { promise: Promised; proof: Proof | null; limits: string }) {
  if (!proof) return null;
  const missed = proof.mistakes.filter((mistake) => !mistake.is_noticed);
  const noticed = proof.mistakes.length - missed.length;
  return (
    <>
      {proof.example && <p>It is not true for <code className="name">{proof.example}</code>{proof.detail && `. ${proof.detail}`}</p>}
      {!proof.example && proof.detail && <pre className="said-by">{proof.detail}</pre>}
      {proof.verdict === "proven" && <p>{NAMES[promise.prover]} proved it. {limits}</p>}
      {proof.mistakes.length > 0 && <p>fastproj made {proof.mistakes.length} small {proof.mistakes.length === 1 ? "mistake" : "mistakes"} in the code, one at a time, and the promise noticed {noticed}.{noticed === 0 && " So it says next to nothing about this code."}</p>}
      {missed.length > 0 && <details><summary>What it did not notice</summary><ul className="mistakes">{missed.map(({ file, line, was, now }) => <li key={`${file}:${line}`}><small>{file}:{line}</small><code>{was}</code><code>{now}</code></li>)}</ul></details>}
      {promise.trusts.length > 0 && <><p>The proof believes this without checking it:</p><pre>{promise.trusts.join("\n")}</pre></>}
    </>
  );
}

/** One promise of the project, with its code. */
export function PromiseItem({ known, children }: { known: Known; children?: ReactNode }) {
  const [isOpen, setIsOpen] = useState(false);
  const { proof, is_current, says, harm, location, end, limits } = known;
  const { standing } = standingOf(proof, is_current);
  const showsReasons = isOpen || standing === "broken";
  return (
    <li>
      <div className="row">
        <span><b>{says}</b>{harm && <small>{harm}</small>}</span>
        <Verdict proof={proof} isCurrent={is_current} />
      </div>
      {showsReasons && <Reasons promise={known} proof={proof} limits={limits} />}
      <p className="row left">
        <button className="action" aria-expanded={isOpen} aria-label={`${isOpen ? "Hide" : "Show"} the proof of: ${says}`} onClick={() => setIsOpen(!isOpen)}>{isOpen ? "Hide the proof" : "Show the proof"}</button>
        {children}
      </p>
      {isOpen && <>
        {known.about.filter(({ location: { file, line } }) => file !== location.file || line !== location.line).map((part) => <Source key={`${part.location.file}:${part.location.line}`} title={part.name} location={part.location} end={part.end} />)}
        <Source title="The proof" location={location} end={end} />
      </>}
    </li>
  );
}

/** In a review: what the change promises, and what it could have broken. */
export function ProvenList({ proven, onOpenFile }: { proven: Proven[]; onOpenFile: (file: string) => void }) {
  // What is old and in order has nothing to tell.
  const isQuiet = (it: Proven) => Number(!it.is_new && it.proof.verdict === "proven");
  return (
    <>
      <h3>Promises, for every input</h3>
      <ul className="promises">{proven.toSorted((a, b) => isQuiet(a) - isQuiet(b)).map(({ promise, proof, is_new, was_broken, limits }) => (
        <li key={promise.id}>
          <p><b>{promise.says}</b></p>
          <p><Verdict proof={proof} isCurrent />{!is_new && <small className="quiet">{was_broken ? "It did not hold before either" : "Promised before"}</small>}</p>
          <details open={proof.verdict !== "proven"}>
            <summary>Why</summary>
            {promise.harm && <p>{promise.harm}</p>}
            <Reasons promise={promise} proof={proof} limits={limits} />
            <p><button className="link" onClick={() => onOpenFile(promise.location.file)}>{promise.location.file}:{promise.location.line}</button></p>
          </details>
        </li>
      ))}</ul>
    </>
  );
}

/** What is promised about the code of a block on the map. */
export function BlockPromises({ places }: { places: { file: string; line: number; end: number }[] }) {
  const [promises, setPromises] = useState<Known[]>();
  // Without an answer the rest of the panel is still useful.
  useEffect(() => { fetchPromises().then((reply) => setPromises(reply.promises), () => {}); }, []);
  const own = inOrder(about(promises ?? [], places));
  if (own.length === 0) return null;
  return (
    <>
      <h3>Promises</h3>
      <ul className="promises">{own.map((known) => <li key={known.id}><p>{known.says}</p><Verdict proof={known.proof} isCurrent={known.is_current} /></li>)}</ul>
      <p><button className="action" onClick={() => go({ type: "promises" })}>See all proofs</button></p>
    </>
  );
}
