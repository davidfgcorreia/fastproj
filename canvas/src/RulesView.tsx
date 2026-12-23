import { type FormEvent, useEffect, useState } from "react";
import { fetchRules, type Rule, type Run, type RulesReply, saveRules } from "./api";
import { Source } from "./Source";
import { TaskForm } from "./TaskForm";

const SHOWN = 20;
/** `component:Menu` reads better as `Menu`. */
const short = (id: string) => id.replace(/^(page|component|endpoint|table):/, "");

function Broken({ rule, breaks, onStarted }: { rule: Rule; breaks: RulesReply["breaks"]; onStarted: (run: Run) => void }) {
  const [isAsking, setIsAsking] = useState(false);
  const [open, setOpen] = useState<number>();
  const [showsAll, setShowsAll] = useState(false);
  const shown = showsAll ? breaks : breaks.slice(0, SHOWN);
  return (
    <details>
      <summary>{breaks.length === 1 ? "1 place breaks it today" : `${breaks.length} places break it today`}</summary>
      <ul className="places">{shown.map(({ from, to, location }, index) => (
        <li key={`${from} ${to}`}>
          <button aria-expanded={open === index} onClick={() => setOpen(open === index ? undefined : index)}>{short(from)} <em>uses</em> {short(to)}</button>
          {open === index && <Source title={short(from)} location={location} />}
        </li>
      ))}</ul>
      {shown.length < breaks.length && <button className="action" onClick={() => setShowsAll(true)}>Show {breaks.length - shown.length} more</button>}
      {isAsking
        ? <TaskForm title={`Keep the rule: ${rule.name}`} goal={`Change the code so that it keeps this rule of the project: ${rule.name}.\n\nThese places break it:\n${breaks.map(({ from, to, location }) => `- ${location.file}:${location.line}: ${from} uses ${to}`).join("\n")}\n\nWhat the app does must stay the same.`} onStarted={onStarted} onCancel={() => setIsAsking(false)} />
        : <p><button className="action" onClick={() => setIsAsking(true)}>Let an agent fix them</button></p>}
    </details>
  );
}

const EMPTY = { name: "", from: "", never: "", except: "" };

/** What agents have to keep to in this project. */
export function RulesView({ onStarted }: { onStarted: (run: Run) => void }) {
  const [reply, setReply] = useState<RulesReply>();
  const [error, setError] = useState<string>();
  const [isBusy, setIsBusy] = useState(true);
  const [draft, setDraft] = useState(EMPTY);

  function take(answer: Promise<RulesReply>, done?: () => void) {
    setIsBusy(true);
    setError(undefined);
    answer.then((reply) => { setReply(reply); done?.(); }, (reason: Error) => setError(reason.message)).finally(() => setIsBusy(false));
  }
  useEffect(() => take(fetchRules()), []);

  const rules = reply?.rules ?? [];
  const add = (rule: Rule, done?: () => void) => take(saveRules([...rules, rule]), done);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const except = draft.except.split(",").map((part) => part.trim()).filter(Boolean);
    add({ name: draft.name.trim(), from: draft.from.trim(), never: draft.never.trim(), except }, () => setDraft(EMPTY));
  };
  const field = (key: keyof typeof EMPTY, label: string, placeholder: string) => (
    <label className="field">{label}<input value={draft[key]} placeholder={placeholder} spellCheck={key === "name"} onChange={(event) => setDraft({ ...draft, [key]: event.target.value })} /></label>
  );
  return (
    <main className="page">
      <h1>Rules of this project</h1>
      <p>Every agent is told these rules, and work that breaks one goes back to the agent. What was already there before does not hold the work back. New rules count for tasks that start after you add them.</p>
      {isBusy && <p role="status">Reading the code…</p>}
      {error && <pre role="alert">{error}</pre>}
      {reply && rules.length === 0 && <p className="quiet">There are no rules yet.</p>}
      <ul className="requests rules">{rules.map((rule) => {
        const breaks = reply?.breaks.filter((found) => found.rule === rule.name) ?? [];
        return (
          <li key={rule.name}>
            <div className="row">
              <span>
                <b>{rule.name}</b>
                <small>{rule.never
                  ? <><code className="name">{rule.from}</code> never uses <code className="name">{rule.never}</code>{rule.except?.length ? <>, except <code className="name">{rule.except.join(", ")}</code></> : null}{breaks.length === 0 && " · kept everywhere"}</>
                  : "Read by the agents that build and review. It cannot be checked in the code."}</small>
              </span>
              <button className="action" aria-label={`Remove the rule ${rule.name}`} disabled={isBusy} onClick={() => take(saveRules(rules.filter((other) => other !== rule)))}>Remove</button>
            </div>
            {breaks.length > 0 && <Broken rule={rule} breaks={breaks} onStarted={onStarted} />}
          </li>
        );
      })}</ul>
      {reply && reply.suggestions.length > 0 && <>
        <h2>Your code already keeps to these</h2>
        <p className="quiet">Add the ones that should stay that way.</p>
        <ul className="requests">{reply.suggestions.map(({ rule, why }) => (
          <li key={rule.name} className="row">
            <span><b>{rule.name}</b><small>{why}</small></span>
            <button className="action" aria-label={`Add the rule ${rule.name}`} disabled={isBusy} onClick={() => add(rule)}>Add</button>
          </li>
        ))}</ul>
      </>}
      {reply && <>
        <h2>Write a rule</h2>
        <form onSubmit={submit}>
          {field("name", "The rule in your words", "Only the billing code talks to Stripe")}
          <div className="pair">
            {field("from", "Who (optional)", "page")}
            {field("never", "Must never use", "table")}
          </div>
          {field("except", "Except (optional)", "app/admin, page:/debug")}
          <p className="quiet">Write <code className="name">page</code>, <code className="name">component</code>, <code className="name">endpoint</code> or <code className="name">table</code>, one of them by name such as <code className="name">endpoint:GET /admin/*</code>, or a folder. Without them, agents follow the words alone.</p>
          <button className="action primary" disabled={isBusy || !draft.name.trim()}>Add the rule</button>
        </form>
      </>}
    </main>
  );
}
