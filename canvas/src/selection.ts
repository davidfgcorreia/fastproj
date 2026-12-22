import type { GraphLink } from "./api";

export type Selection = { type: "node"; id: string } | { type: "link"; id: string } | { type: "file"; file: string } | ({ type: "area" } & Area);
/** A box of the map. */
export type Area = { id: string; name: string; place: string; blocks: string[] };

export const linkId = ({ from, kind, to }: Pick<GraphLink, "from" | "kind" | "to">) => `${from} ${kind} ${to}`;
