import type { GraphLink, GraphNode, NodeKind } from "./api";

/** The columns of the map, from what the user sees to where the data is. */
export const COLUMNS = ["page", "component", "endpoint", "table"] as const satisfies NodeKind[];
export type Column = (typeof COLUMNS)[number];
/** One, and several. */
export const COLUMN_WORDS: Record<NodeKind, [string, string]> = { page: ["page", "pages"], component: ["component", "components"], endpoint: ["endpoint", "endpoints"], table: ["table", "tables"], module: ["file", "files"] };
export const COLUMN_NAMES: Record<Column, string> = { page: "Pages", component: "Components", endpoint: "API", table: "Data" };

const ACCOUNT = "Account";
/** Parts that serve several flows, such as a menu. */
export const SHARED = "Shared";
/** Flows with too few blocks for a row of their own. */
export const OTHER = "Other";

const ACCOUNT_WORDS = new Set([
  "login", "logout", "signin", "signup", "signout", "register", "registration", "auth", "oauth", "sso", "saml", "password", "passwords",
  "reset", "recover", "recovery", "forgot", "verify", "verification", "session", "sessions", "me", "profile", "account",
]);
/** Parts of an address that say nothing about what it is for. */
const EMPTY_WORDS = /^(api|rest|rpc|trpc|v\d+|internal|private|public|admin|app|dashboard|)$/;
const isValue = (part: string) => /^[:[{$*(]/.test(part);
/** Some apps have a folder for each address they answer to, such as `app.example.com`. */
const isHost = (part: string) => /^[\w-]+(\.[\w-]+)+$/.test(part);
const words = (text: string) => text.replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

/** Makes `Items`, `item` and `items` the same. */
export function singular(word: string) {
  if (/(ss|us|is)$/.test(word) || word.length < 4) return word;
  if (word.endsWith("ies")) return `${word.slice(0, -3)}y`;
  if (/(ches|shes|xes|sses)$/.test(word)) return word.slice(0, -2);
  return word.endsWith("s") ? word.slice(0, -1) : word;
}

const parts = (address: string) => address.replace(/^[A-Z]+ /, "").split("/").filter((part) => part && !isValue(part) && !isHost(part));

/** What an address is about: the first part of it that says something. */
function subject(address: string): string | undefined {
  const all = parts(address);
  if (all.some((part) => words(part).some((word) => ACCOUNT_WORDS.has(word)))) return ACCOUNT;
  const first = all.find((part) => !EMPTY_WORDS.test(part));
  return first && words(first).map(singular).join(" ");
}

/** The most frequent one. Many parts ask who is signed in, so that only counts when nothing else does. */
function most(votes: string[]): string | undefined {
  const counts = new Map<string, number>();
  for (const vote of votes) if (vote !== ACCOUNT) counts.set(vote, (counts.get(vote) ?? 0) + 1);
  const best = [...counts].sort(([a, x], [b, y]) => y - x || a.localeCompare(b))[0]?.[0];
  return best ?? (votes.length > 0 ? ACCOUNT : undefined);
}

function neighbours(links: GraphLink[], from: "from" | "to", to: "from" | "to") {
  const found = new Map<string, string[]>();
  for (const link of links) found.set(link[from], [...(found.get(link[from]) ?? []), link[to]]);
  return (id: string) => found.get(id) ?? [];
}

function reach(start: string, next: (id: string) => string[]) {
  const seen = new Set([start]);
  for (const id of seen) for (const other of next(id)) seen.add(other);
  seen.delete(start);
  return [...seen];
}

const title = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** The flow of each block, by its id: what the block is about, such as `Items` or `Account`. */
export function flows({ nodes, links }: { nodes: GraphNode[]; links: GraphLink[] }): Map<string, string> {
  const found = new Map<string, string>();
  const names = new Map<string, string>();
  const name = (key: string, text: string) => { if (!names.has(key) || text.length > (names.get(key)?.length ?? 0)) names.set(key, text); };
  for (const node of nodes) {
    if (node.kind === "table") {
      const own = words(node.label.split(".").pop() ?? node.label);
      const key = own.map(singular).join(" ");
      found.set(node.id, key);
      name(key, own.join(" "));
    } else if (node.kind === "endpoint") {
      const key = subject(node.label) ?? OTHER;
      found.set(node.id, key);
      const text = parts(node.label).find((part) => !EMPTY_WORDS.test(part));
      if (text && key !== ACCOUNT) name(key, words(text).join(" "));
    }
  }
  const known = new Set(found.values());
  const named = (text: string) => {
    const own = words(text).map(singular);
    return own.some((word) => ACCOUNT_WORDS.has(word)) ? ACCOUNT : [...known].find((key) => own.includes(key));
  };
  const own = links.filter((link) => !link.shared);
  const requests = neighbours(own.filter((link) => link.kind === "http"), "from", "to");
  const shows = neighbours(own.filter((link) => link.kind === "renders"), "from", "to");
  const shownBy = neighbours(own.filter((link) => link.kind === "renders"), "to", "from");
  const about = (ids: string[]) => ids.flatMap((id) => found.get(id) ?? []);

  for (const node of nodes) {
    if (node.kind !== "page") continue;
    const key = subject(node.label);
    if (key === ACCOUNT || (key && known.has(key))) found.set(node.id, key);
    else {
      const asked = [node.id, ...reach(node.id, shows)].flatMap(requests);
      const flow = parts(node.label).length === 0 ? "home" : most(about(asked)) ?? key ?? OTHER;
      found.set(node.id, flow);
      if (key === flow) name(flow, parts(node.label).find((part) => !EMPTY_WORDS.test(part)) ?? flow);
    }
  }
  for (const node of nodes) {
    if (found.has(node.id)) continue;
    // A component is about what it asks for, then what it is called, then where it is shown.
    const users = new Set(about(reach(node.id, shownBy)));
    const flow = most(about(requests(node.id)))
      ?? named(node.label) ?? named(node.location.file.split("/").slice(-2, -1).join(" "))
      ?? (users.size === 1 ? [...users][0] : undefined)
      ?? (users.size > 1 ? SHARED : most(about(reach(node.id, shows).flatMap(requests))))
      ?? SHARED;
    found.set(node.id, flow);
  }

  const sizes = new Map<string, number>();
  for (const flow of found.values()) sizes.set(flow, (sizes.get(flow) ?? 0) + 1);
  // Where the user put something counts more than any guess.
  const chosen = new Map(nodes.flatMap((node) => (node.flow?.trim() ? [[node.id, node.flow.trim()] as const] : [])));
  const smallest = sizes.size > 12 ? 4 : 2;
  const isLarge = (flow: string) => (sizes.get(flow) ?? 0) >= smallest;
  /** `default domain` has no row of its own, and belongs to `domain`. The last word says what it is. */
  const widerThan = (flow: string) => flow.split(" ").reverse().find((word) => word !== flow && isLarge(word));
  const rows = new Map([...found].map(([id, flow]) => {
    if (flow === ACCOUNT || flow === SHARED || flow === "home") return [id, title(flow)];
    const row = isLarge(flow) ? flow : widerThan(flow);
    return [id, row === undefined ? OTHER : title(names.get(row) ?? row)];
  }));
  const existing = new Map([...rows.values()].map((name) => [singular(name.toLowerCase()), name]));
  for (const [id, flow] of chosen) rows.set(id, existing.get(singular(flow.toLowerCase())) ?? title(flow));
  return rows;
}
