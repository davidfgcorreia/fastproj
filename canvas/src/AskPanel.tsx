import { useEffect, useRef, useState } from "react";
import { fetchInquiries, inquire, type Inquiries, stopInquiry } from "./api";
import { learn } from "./learned";
import { poll } from "./poll";
import { Prose } from "./Prose";
import { go } from "./route";
import { Source } from "./Source";
import { Way } from "./Way";

const EVERY_MS = 1500;
/** Survives a look at one of the blocks. */
let lastOpen: string | undefined;

/** Answers questions about the project. The map lights up what the answer is about. */
export function AskPanel({ text: given, onAnswer, onOpen, onEnd }: { /** A question that is only written down so far. */ text: string; onAnswer: (blocks: string[]) => void; onOpen: (id: string) => void; onEnd: () => void }) {
  const [reply, setReply] = useState<Inquiries>();
  const [text, setText] = useState(given);
  const [open, setOpen] = useState(lastOpen);
  const [failure, setFailure] = useState<string>();
  const [round, setRound] = useState(0);
  const fail = (reason: Error) => setFailure(reason.message);
  const isBusy = reply?.asking != null;
  useEffect(() => poll(fetchInquiries, setReply, fail, isBusy ? EVERY_MS : undefined), [isBusy, round]);
  useEffect(() => { if (given) setText(given); }, [given]);
  const show = (question: string | undefined) => { lastOpen = question; setOpen(question); };
  const answered = reply?.answered ?? [];
  // While somebody writes a new question, or waits for its answer, no old one is in the way.
  const shown = isBusy ? undefined : answered.find(({ question }) => question === open);
  useEffect(() => { if (shown) onAnswer(shown.blocks); }, [shown]);
  const others = answered.filter((inquiry) => inquiry !== shown);
  const heading = useRef<HTMLHeadingElement>(null);
  // The question that was sent is at the bottom, and its answer starts at the top.
  useEffect(() => { if (shown) { learn("asked"); heading.current?.closest("aside")?.scrollTo({ top: 0 }); } }, [shown]);
  const send = () => {
    const question = text.trim();
    if (!question || isBusy) return;
    setFailure(undefined);
    inquire(question).then(() => { setText(""); go({ type: "repo", view: "architecture", ask: "" }); show(question); setRound((round) => round + 1); }, fail);
  };
  const problem = failure ?? reply?.problem;
  return (
    <>
      <p className="row"><b>Ask about this project</b><button className="link" onClick={() => { show(undefined); onEnd(); }}>Close</button></p>
      {shown && <>
        <h2 ref={heading}>{shown.question}</h2>
        {shown.answer.split(/\n\s*\n/).map((part, index) => <p key={index}><Prose text={part} /></p>)}
        {shown.blocks.length > 0 && <><h3>On the map</h3><Way blocks={shown.blocks} onOpen={onOpen} /></>}
        {shown.places.length > 0 && <><h3>In the code</h3>{shown.places.map((place) => (
          <details key={`${place.file}:${place.line}`}><summary>{place.title}<small className="quiet"> {place.file.split("/").at(-1)}:{place.line}</small></summary><Source title={place.title} location={place} /></details>
        ))}</>}
      </>}
      {isBusy && <div className="panel-offer" role="status">
        <p><b>{reply?.asking}</b></p>
        <p className="quiet">Claude is reading the code. This can take a minute or two, and you can leave this page.</p>
        <button className="action" onClick={() => void stopInquiry().catch(fail)}>Stop</button>
      </div>}
      {problem && <p role="alert">{problem}</p>}
      {!isBusy && <form className="ask-more" onSubmit={(event) => { event.preventDefault(); send(); }}>
        <textarea
          autoFocus={!shown} aria-label="Your question" rows={3} value={text} placeholder={shown ? "Ask something else, also about this answer" : "What happens when somebody signs in?"} onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); send(); } }}
        />
        <p className="row"><small className="quiet">Costs up to $0.50</small><button className="action primary" disabled={!text.trim()}>Ask</button></p>
      </form>}
      {others.length > 0 && <><h3>Asked before</h3><ul className="requests">{others.map((inquiry, index) => (
        <li key={index}><button onClick={() => show(inquiry.question)}><b>{inquiry.question}</b></button></li>
      ))}</ul></>}
    </>
  );
}
