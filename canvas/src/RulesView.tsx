import { Intro } from "./Intro";
import { NetTabs } from "./NetTabs";
import { type FormEvent, useEffect, useState } from "react";
import { declineRule, fetchRules, learnRules, type Rule, type Run, type RulesReply, saveRules } from "./api";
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

const FEW_TASKS = 2;

/** What the user keeps saying, as rules they could make of it. */
function Lessons({ reply, isBusy, onAdd, onTake }: { reply: RulesReply; isBusy: boolean; onAdd: (rule: Rule) => void; onTake: (answer: Promise<RulesReply>) => void }) {
  const { lessons, remarks, tasks, read } = reply;
  const isNew = remarks > read;
  return (
    <section>
      <h2>What you keep telling agents</h2>
      {tasks < FEW_TASKS
        ? <p className="quiet">When you say the same about several tasks, fastproj can make a rule of it. You have commented on {tasks === 0 ? "no task" : "one task"} so far.</p>
        : <p className="quiet">{lessons.length > 0 ? "You said these about more than one task." : read > 0 && !isNew ? "Claude has read all your comments, and has no other rule to suggest." : `You made ${remarks} comments on ${tasks} tasks. Claude can look for what repeats.`}</p>}
      {lessons.length > 0 && <ul className="requests">{lessons.map(({ rule, said }) => (
        <li key={rule.name}>
          <div className="row">
            <span><b>{rule.name}</b><small>{rule.never ? <><code className="name">{rule.from}</code> never uses <code className="name">{rule.never}</code></> : "Read by the agents that build and review"}</small></span>
            <span className="row"><button className="action plain" aria-label={`Never suggest ${rule.name}`} disabled={isBusy} onClick={() => onTake(declineRule(rule.name))}>Not a rule</button><button className="action" aria-label={`Add the rule ${rule.name}`} disabled={isBusy} onClick={() => onAdd(rule)}>Add</button></span>
          </div>
          <details><summary>You said it {said.length} times</summary><ul className="quotes">{said.map(({ task, text }, index) => <li key={index}><small>{task}</small><p>{text}</p></li>)}</ul></details>
        </li>
      ))}</ul>}
      {tasks >= FEW_TASKS && isNew && <p><button className="action" disabled={isBusy} onClick={() => onTake(learnRules())}>{read > 0 ? "Look again, with your new comments" : "Find rules in my comments"}</button></p>}
    </section>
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
      <NetTabs at="rules" />
      <Intro scene="rules" title="What agents must never do" steps={[["Add a rule", "fastproj suggests those that your code already keeps."], ["Every agent is told", "From the next task on."], ["Broken means back", "Work that breaks a rule goes back to the agent before you see it. Old code does not count."]]}>
        Such as: pages never use the database directly. You say it once, and nobody has to remember it.
      </Intro>
      {isBusy && <p role="status">{reply ? "One moment…" : "Reading the code…"}</p>}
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
        <div className="row"><p className="quiet">Add the ones that should stay that way.</p>{reply.suggestions.length > 1 && <button className="action" disabled={isBusy} onClick={() => take(saveRules([...rules, ...reply.suggestions.map(({ rule }) => rule)]))}>Add all {reply.suggestions.length}</button>}</div>
        <ul className="requests">{reply.suggestions.map(({ rule, why }) => (
          <li key={rule.name} className="row">
            <span><b>{rule.name}</b><small>{why}</small></span>
            <button className="action" aria-label={`Add the rule ${rule.name}`} disabled={isBusy} onClick={() => add(rule)}>Add</button>
          </li>
        ))}</ul>
      </>}
      {reply && <Lessons reply={reply} isBusy={isBusy} onAdd={add} onTake={take} />}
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
