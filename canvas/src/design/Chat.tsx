import { type FormEvent, useEffect, useRef, useState } from "react";
import { type Feature, type Message, type Question, retryChat, say } from "../api";
import { Prose } from "../Prose";

/** Something on the map that a message is about. */
export type Place = { id: string; name: string };

const OTHER = "Something else";

function Ask({ question, answer, onAnswer }: { question: Question; answer: string[]; onAnswer: (answer: string[]) => void }) {
  const known = question.options.map((option) => option.label);
  const own = answer.find((text) => !known.includes(text));
  const toggle = (label: string) => {
    if (!question.takes_several) onAnswer([label]);
    else onAnswer(answer.includes(label) ? answer.filter((other) => other !== label) : [...answer, label]);
  };
  const name = question.text;
  const kind = question.takes_several ? "checkbox" : "radio";
  return (
    <fieldset className="ask">
      <legend>{question.text}</legend>
      {question.options.map(({ label, description }) => (
        <label key={label}>
          <input type={kind} name={name} checked={answer.includes(label)} onChange={() => toggle(label)} />
          <span><strong>{label}</strong>{description && <small>{description}</small>}</span>
        </label>
      ))}
      <label>
        <input type={kind} name={name} checked={own !== undefined} onChange={() => toggle(own ?? "")} />
        <span><strong>{OTHER}</strong>
          {own !== undefined && <input aria-label={`Your answer to: ${question.text}`} autoFocus value={own}
            onChange={(event) => onAnswer([...answer.filter((text) => known.includes(text)), event.target.value])} />}
        </span>
      </label>
    </fieldset>
  );
}

function Questions({ questions, onSend, isBusy }: { questions: Question[]; onSend: (text: string) => void; isBusy: boolean }) {
  const [answers, setAnswers] = useState<string[][]>(questions.map(() => []));
  const isDone = answers.every((answer) => answer.some((text) => text.trim()));
  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      onSend(questions.map((question, index) => `${question.text}\n→ ${answers[index]?.filter((text) => text.trim()).join(", ")}`).join("\n\n"));
    }}>
      {questions.map((question, index) => (
        <Ask key={question.text} question={question} answer={answers[index] ?? []}
          onAnswer={(answer) => setAnswers((all) => all.map((old, other) => (other === index ? answer : old)))} />
      ))}
      <button className="action primary" disabled={!isDone || isBusy}>Answer</button>
    </form>
  );
}

const Said = ({ message }: { message: Message }) => (
  <li data-from={message.is_user ? "user" : "claude"}>
    {message.about && <small>About {message.about}</small>}
    {message.is_user ? <p>{message.text}</p> : <Prose text={message.text} />}
  </li>
);

export function Transcript({ feature, onChange }: { feature: Feature; onChange: (feature: Feature) => void }) {
  const [error, setError] = useState<string>();
  const end = useRef<HTMLDivElement>(null);
  const { chat, busy, problem } = feature;
  // Opening a feature starts at its top. Only something new is scrolled to.
  const before = useRef(chat.length);
  useEffect(() => {
    if (chat.length > before.current) end.current?.scrollIntoView({ block: "nearest" });
    before.current = chat.length;
  }, [chat.length]);
  const act = (work: Promise<Feature>) => { setError(undefined); work.then(onChange, (reason: Error) => setError(reason.message)); };
  const last = chat.at(-1);
  const isOpen = feature.stage.name === "designing";
  // What was said last is what counts. The rest is there for who wants it.
  const from = Math.max(0, chat.findLastIndex((message) => message.is_user));
  return (
    <div className="chat">
      {from > 0 && <details className="earlier"><summary>{from === 1 ? "One earlier message" : `${from} earlier messages`}</summary><ul>{chat.slice(0, from).map((message, index) => <Said key={index} message={message} />)}</ul></details>}
      <ul>{chat.slice(from).map((message, index) => <Said key={from + index} message={message} />)}</ul>
      {isOpen && last && last.questions.length > 0 && (
        <Questions key={chat.length} questions={last.questions} isBusy={busy !== null} onSend={(text) => act(say(feature.id, text, null))} />
      )}
      {busy === "thinking" && <p role="status" className="quiet">Claude reads the code and thinks…</p>}
      {busy === "splitting" && <p role="status" className="quiet">Claude splits the design into tickets…</p>}
      {problem && <p role="alert">{problem}</p>}
      {problem && isOpen && last?.is_user && <button className="action" onClick={() => act(retryChat(feature.id))}>Try again</button>}
      {error && <p role="alert">{error}</p>}
      <div ref={end} />
    </div>
  );
}

/** The message box under everything. It says what the message is about. */
export function Composer({ placeholder, label, price, about, isBusy, onClear, onSend }: {
  placeholder: string; label: string; /** What sending it can cost. */ price?: string; about?: Place; isBusy: boolean; onClear?: () => void; onSend: (text: string) => Promise<unknown>;
}) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string>();
  const [isSending, setIsSending] = useState(false);
  function send(event?: FormEvent) {
    event?.preventDefault();
    if (!text.trim() || isBusy || isSending) return;
    setIsSending(true);
    setError(undefined);
    onSend(text).then(() => setText(""), (reason: Error) => setError(reason.message)).finally(() => setIsSending(false));
  }
  return (
    <form className="composer" onSubmit={send}>
      {about && <p className="row"><span>About <strong>{about.name}</strong></span>{onClear && <button type="button" className="action" onClick={onClear}>About the whole feature</button>}</p>}
      <textarea
        rows={3} aria-label={label} placeholder={placeholder} value={text} onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => { if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); send(); } }}
      />
      <div className="row"><small className="quiet" title="Enter sends, Shift+Enter starts a new line">{price ?? "Enter sends, Shift+Enter starts a new line"}</small><button className="action primary" disabled={isBusy || isSending || !text.trim()}>Send</button></div>
      {error && <p role="alert">{error}</p>}
    </form>
  );
}
