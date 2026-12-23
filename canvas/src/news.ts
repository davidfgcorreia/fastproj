import { useEffect, useRef, useState } from "react";
import { go } from "./route";
import type { Task } from "./tasks";

/** The tasks that need the user, or are done, and did not when they were seen before. */
export function newsIn(before: Task[], now: Task[]): Task[] {
  const known = new Map(before.map((task) => [task.id, task]));
  return now.filter(({ id, group, note }) => {
    const old = known.get(id);
    return (group === "ready" && old?.group !== "ready") || (group === "needs-you" && (old?.group !== "needs-you" || old.note !== note));
  });
}

const KEY = "fastproj-notifies";
export type Notifying = "on" | "off" | "blocked";
const read = (): Notifying => (
  !("Notification" in window) || Notification.permission === "denied" ? "blocked"
    : Notification.permission === "granted" && localStorage.getItem(KEY) !== "off" ? "on" : "off"
);

/** Tells the user on their desktop what happened while they were looking at something else. */
export function useNews(tasks: Task[] | undefined, repo: string) {
  const [notifying, setNotifying] = useState(read);
  const before = useRef<Task[]>(undefined);
  const waiting = tasks?.filter(({ group }) => group === "needs-you").length ?? 0;
  useEffect(() => { document.title = `${waiting > 0 ? `(${waiting}) ` : ""}${repo} · fastproj`; }, [waiting, repo]);
  useEffect(() => {
    if (!tasks) return;
    const news = before.current ? newsIn(before.current, tasks) : [];
    before.current = tasks;
    if (notifying !== "on" || document.hasFocus()) return;
    for (const { id, title, group, note, route } of news) {
      // The tag keeps two open windows from saying the same thing twice.
      const shown = new Notification(group === "ready" ? `${title} is ready` : `${title} needs you`, { body: note, tag: `${repo} ${id}` });
      shown.onclick = () => { window.focus(); go(route); shown.close(); };
    }
  }, [tasks, notifying, repo]);
  const toggle = async () => {
    if (notifying === "on") localStorage.setItem(KEY, "off");
    else {
      localStorage.removeItem(KEY);
      await Notification.requestPermission();
    }
    setNotifying(read());
  };
  return { notifying, toggle };
}
