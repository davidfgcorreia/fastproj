import { Icon } from "./Icons";
import { Menu } from "./Menu";
import type { Notifying, useNews } from "./news";
import { go } from "./route";
import type { Group, Task } from "./tasks";

const GROUPS: Record<Exclude<Group, "finished">, string> = { "needs-you": "Needs you", working: "Working", ready: "Ready" };

function Item({ task: { title, note, moment, route, id }, selected, onChoose }: { task: Task; selected: string | undefined; onChoose?: () => void }) {
  return (
    <button className="task" aria-current={id === selected ? "page" : undefined} title={`${title}: ${note}`} onClick={() => { go(route); onChoose?.(); }}>
      <span>{title}</span><small>{moment && `${moment}. `}{note}</small>
    </button>
  );
}

/** A button that opens a list of tasks. */
const More = ({ text, tasks, selected }: { text: string; tasks: Task[]; selected: string | undefined }) => (
  <Menu className="action plain" label={text}>{(close) => tasks.map((task) => <Item key={task.id} task={task} selected={selected} onChoose={close} />)}</Menu>
);

const BELL: Record<Notifying, string> = {
  on: "You are told on your desktop when a task needs you or is ready. Click to stop that.",
  off: "Tell me on my desktop when a task needs me or is ready",
  blocked: "Your browser does not let this page notify you. Allow it in the settings of the page.",
};

/** More than this of one kind go behind a button, so that every kind stays in view. */
const SHOWN = 2;

/** What is going on. Pages are in the sidebar, so this only has work. */
export function TaskBar({ tasks, news: { notifying, toggle }, selected, error }: { tasks: Task[] | undefined; news: ReturnType<typeof useNews>; selected: string | undefined; error: string | undefined }) {
  const finished = tasks?.filter(({ group }) => group === "finished") ?? [];
  return (
    <header>
      <div className="tasks" role="group" aria-label="Tasks">
        {tasks && tasks.length === finished.length && <span className="quiet">{finished.length > 0 ? "Nothing is waiting for you" : "No tasks yet"}</span>}
        {(["needs-you", "working", "ready"] as const).map((group) => {
          const own = tasks?.filter((task) => task.group === group) ?? [];
          // The one that is open stays in view.
          const open = own.findIndex(({ id }) => id === selected);
          const shown = open >= SHOWN ? [...own.slice(0, SHOWN - 1), ...own.slice(open, open + 1)] : own.slice(0, SHOWN);
          const rest = own.filter((task) => !shown.includes(task));
          return own.length > 0 && (
            <section key={group} data-group={group} aria-label={GROUPS[group]}>
              <h2>{GROUPS[group]} <b>{own.length}</b></h2>
              {shown.map((task) => <Item key={task.id} task={task} selected={selected} />)}
              {rest.length > 0 && <More text={`+${rest.length}`} tasks={rest} selected={selected} />}
            </section>
          );
        })}
      </div>
      {error && <span role="alert" title={error}>Could not read the runs</span>}
      {finished.length > 0 && <More text={`${finished.length} finished`} tasks={finished} selected={selected} />}
      <button className="action plain only-icon" aria-label="Desktop notifications" aria-pressed={notifying === "on"} title={BELL[notifying]} disabled={notifying === "blocked"} onClick={() => void toggle()}>
        <Icon name={notifying === "on" ? "bell" : "bell-off"} />
      </button>
    </header>
  );
}
