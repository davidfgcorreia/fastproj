import { useEffect, useState } from "react";
import { fetchGraph, type GraphReply } from "./api";

export type Kind = GraphReply["kind"];
type Watcher = () => void;

/** The graphs of the code. They are kept while the user is on other pages, and looked at again when they come back to the window. */
const store: { graphs: Partial<Record<Kind, GraphReply>>; errors: Partial<Record<Kind, string>>; reading: Set<Kind> } = { graphs: {}, errors: {}, reading: new Set() };
const watchers = new Set<Watcher>();
const tell = () => { for (const watcher of watchers) watcher(); };

async function check(kind: Kind) {
  if (store.reading.has(kind)) return;
  store.reading.add(kind);
  tell();
  try {
    // What the server remembers is there at once. The second question is about the code as it is now.
    if (!store.graphs[kind]) { store.graphs[kind] = await fetchGraph(kind); tell(); }
    const next = await fetchGraph(kind, store.graphs[kind]?.mark);
    if (next) store.graphs[kind] = next;
    delete store.errors[kind];
  } catch (reason) {
    store.errors[kind] = (reason as Error).message;
  }
  store.reading.delete(kind);
  tell();
}

// Before React starts.
void check("architecture");

export function useCode(kind: Kind) {
  const [, setCount] = useState(0);
  useEffect(() => {
    const watcher = () => setCount((count) => count + 1);
    const look = () => { if (document.visibilityState === "visible") void check(kind); };
    watchers.add(watcher);
    watcher();
    look();
    window.addEventListener("focus", look);
    document.addEventListener("visibilitychange", look);
    return () => { watchers.delete(watcher); window.removeEventListener("focus", look); document.removeEventListener("visibilitychange", look); };
  }, [kind]);
  return { repo: store.graphs[kind]?.repo, graph: store.graphs[kind]?.graph, error: store.errors[kind], isReading: store.reading.has(kind) };
}
