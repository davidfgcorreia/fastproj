import { useEffect, useState } from "react";
import type { GraphNode } from "./api";
import { NODE, type Size } from "./layout";

export type Live =
  | { step: "asking" }
  | { step: "starting" }
  | { step: "open"; url: string; visit: number }
  | { step: "failed"; message: string };

export type LiveControls = { live: Live | undefined; show: () => void; load: (path: string) => void; /** Shows an address of the page, wherever the user is. */ open: (path: string) => void; back: () => void; close: () => void };

const PARAMETER = /:\w+|\{\w+\}/;

const SIZES: Record<Live["step"] | "closed", Size> = {
  closed: { width: NODE.width, height: 100 },
  starting: { width: NODE.width, height: 110 },
  asking: { width: 300, height: 140 },
  open: { width: 990, height: 700 },
  failed: { width: 420, height: 240 },
};
export const liveSize = (live: Live | undefined) => SIZES[live?.step ?? "closed"];

/** The live pages of one app, by block id. `start` starts it, or finds it running. A new turn of the agent closes them, because the server stops the app. */
export function useLivePages(start: () => Promise<{ url: string; entry: string | null }>, isFinished: boolean) {
  const [pages, setPages] = useState<ReadonlyMap<string, Live>>(new Map());
  const [latest, setLatest] = useState<string>();
  useEffect(() => {
    if (isFinished) return;
    setPages(new Map());
    setLatest(undefined);
  }, [isFinished]);

  const set = (id: string, live: Live | undefined) => setPages((old) => {
    const next = new Map(old);
    if (live) next.set(id, live);
    else next.delete(id);
    return next;
  });
  const load = (id: string, path: string) => {
    set(id, { step: "starting" });
    // The user may close the block while the app starts. It then stays closed.
    const finish = (live: Live) => setPages((old) => (old.get(id)?.step === "starting" ? new Map(old).set(id, live) : old));
    start().then(
      ({ url, entry }) => {
        const to = path.startsWith("/") ? path : `/${path}`;
        finish({ step: "open", visit: 0, url: entry ? `${entry}?${new URLSearchParams({ to })}` : `${url}${to}` });
      },
      (reason: Error) => finish({ step: "failed", message: reason.message }),
    );
  };
  const controls = ({ id, label }: GraphNode): LiveControls => ({
    live: pages.get(id),
    show: () => {
      setLatest(id);
      if (PARAMETER.test(label)) set(id, { step: "asking" });
      else load(id, label);
    },
    load: (path) => load(id, path),
    open: (path) => { setLatest(id); load(id, path); },
    back: () => setPages((old) => {
      const live = old.get(id);
      return live?.step === "open" ? new Map(old).set(id, { ...live, visit: live.visit + 1 }) : old;
    }),
    close: () => { set(id, undefined); setLatest(undefined); },
  });
  return { pages, latest, controls };
}
