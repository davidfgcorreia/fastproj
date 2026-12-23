import { useEffect, useState } from "react";
import type { GraphNode, PageCopy, PointedAt } from "./api";
import { NODE, type Size } from "./layout";

export type Live =
  | { step: "asking" }
  | { step: "starting" }
  | { step: "open"; url: string; visit: number }
  | { step: "failed"; message: string };

/** What the user chose in the live page of a block. */
export type Pointed = { count: number; block: string; pick: PointedAt; page: PageCopy };

export type LiveControls = { live: Live | undefined; show: () => void; load: (path: string) => void; /** Shows an address of the page, wherever the user is. */ open: (path: string) => void; back: () => void; close: () => void; /** The user chose something in it. Missing where no change can be asked for. */ point?: (pick: PointedAt, page: PageCopy) => void };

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
export function useLivePages(start: () => Promise<{ url: string; entry: string | null }>, isFinished: boolean, canPoint = false) {
  const [pages, setPages] = useState<ReadonlyMap<string, Live>>(new Map());
  const [latest, setLatest] = useState<string>();
  const [pointed, setPointed] = useState<Pointed>();
  useEffect(() => {
    if (isFinished) return;
    setPages(new Map());
    setLatest(undefined);
    setPointed(undefined);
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
        // This page of the server shows the app in a frame, and lets the user choose something in it.
        const page = `/__fastproj/point?${new URLSearchParams({ to: path.startsWith("/") ? path : `/${path}`, for: window.location.origin })}`;
        finish({ step: "open", visit: 0, url: entry ? `${entry}?${new URLSearchParams({ to: page })}` : `${url}${page}` });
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
    point: canPoint ? (pick, page) => setPointed((old) => ({ count: (old?.count ?? 0) + 1, block: id, pick, page })) : undefined,
  });
  return { pages, latest, controls, pointed, clearPointed: () => setPointed(undefined) };
}
