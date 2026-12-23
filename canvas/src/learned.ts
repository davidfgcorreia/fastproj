import { useSyncExternalStore } from "react";

/** What a new user tries once. Each one is ticked off when it happened, wherever that was. */
export type Lesson = "example" | "asked" | "started" | "looked" | "kept";
const KEY = "fastproj-learned";
const listeners = new Set<() => void>();
const read = () => localStorage.getItem(KEY) ?? "";

export function learn(...lessons: (Lesson | "hidden")[]) {
  const known = new Set(read().split(" ").filter(Boolean));
  const before = known.size;
  for (const lesson of lessons) known.add(lesson);
  if (known.size === before) return;
  localStorage.setItem(KEY, [...known].join(" "));
  for (const listener of listeners) listener();
}

export function useLearned(): ReadonlySet<string> {
  const text = useSyncExternalStore((listener) => { listeners.add(listener); return () => listeners.delete(listener); }, read);
  return new Set(text.split(" ").filter(Boolean));
}
