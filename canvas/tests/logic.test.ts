import { expect, test } from "bun:test";
import type { Activity, Design, Graph, GraphLink, GraphNode, NodeKind } from "../src/api";
import { type Draft, type DraftBlock, EMPTY, fromDesign, merge, named, toDesign } from "../src/draft";
import { flows } from "../src/flows";
import { matrix } from "../src/matrix";
import { instruction } from "../src/notes";
import { plan, presence } from "../src/presence";
import { visualOnly, without, withoutShared } from "../src/simplify";

const NOTHING: Graph = { nodes: [], links: [], unresolved: [] };
const block = (key: string, kind: DraftBlock["kind"], label: string, purpose = ""): DraftBlock => (
  { key, isNew: key.startsWith("new-"), kind, label, purpose, inputs: "", outputs: "", rules: "", acceptance: "", x: 500, y: 60 }
);
const totals = block("new-1", "endpoint", "GET /api/totals", "first");
const sent: Draft = { title: "", goal: "", blocks: [totals], links: [] };
const labels = (draft: Draft) => draft.blocks.map((block) => `${block.label}: ${block.purpose}`);

/** What the canvas holds after Claude answered `design` while the user went from `sent` to `now`. */
const answered = (design: Design, now: Draft) => merge(fromDesign(design, NOTHING, sent), sent, now);

test("what the user draws while Claude draws is kept", () => {
  const now = { ...sent, title: "Totals", blocks: [{ ...totals, purpose: "typed" }, block("new-2", "page", "/totals")] };
  const after = answered({ ...toDesign(sent), title: "Other", goal: "Goal" }, now);
  expect(labels(after)).toEqual(["GET /api/totals: typed", "/totals: "]);
  expect([after.title, after.goal]).toEqual(["Totals", "Goal"]);
});

test("a block that the user removed while Claude draws does not come back", () => {
  const design = toDesign({ ...sent, links: [{ from: "page:/x", to: "new-1", kind: "http" }] });
  const after = answered(design, { ...sent, blocks: [] });
  expect([after.blocks, after.links]).toEqual([[], []]);
});

test("Claude can change and remove what the user left alone", () => {
  const design = toDesign({ ...sent, blocks: [{ ...totals, purpose: "better" }] });
  expect(labels(answered(design, sent))).toEqual(["GET /api/totals: better"]);
  expect(labels(answered({ ...design, blocks: [] }, sent))).toEqual([]);
});

test("a block that the user connected stays when Claude replaces it", () => {
  const orders = block("new-3", "table", "orders");
  const link = { from: "new-1", to: "new-3", kind: "reads" as const };
  const design = { ...toDesign(sent), blocks: toDesign({ ...sent, blocks: [{ ...totals, label: "GET /api/sums" }] }).blocks };
  const after = answered(design, { ...sent, blocks: [totals, orders], links: [link] });
  expect(labels(after)).toEqual(["GET /api/sums: first", "GET /api/totals: first", "orders: "]);
  expect(after.links).toEqual([link]);
});

test("a block that both drew is one block", () => {
  const page = block("new-2", "page", "/totals");
  const design = toDesign({ ...sent, blocks: [totals, { ...page, purpose: "by Claude" }], links: [{ from: "new-2", to: "new-1", kind: "http" }] });
  const after = answered(design, { ...sent, blocks: [totals, { ...page, key: "new-mine", rules: "mine" }] });
  expect(labels(after)).toEqual(["GET /api/totals: first", "/totals: by Claude"]);
  expect(after.blocks[1]?.rules).toBe("mine");
  expect(after.links).toEqual([{ from: "new-mine", to: "new-1", kind: "http" }]);
});

test("a block that both named the same is one block", () => {
  const sums = { ...totals, label: "GET /api/sums" };
  const after = answered(toDesign({ ...sent, blocks: [sums] }), { ...sent, blocks: [sums] });
  expect(after.blocks.map(({ key, label }) => [key, label])).toEqual([["new-1", "GET /api/sums"]]);
});

test("a new block takes the name that the user gave another one", () => {
  const sums = block("new-7", "endpoint", "GET /api/sums");
  const after = answered(toDesign({ ...sent, blocks: [totals, sums] }), { ...sent, blocks: [{ ...totals, label: "GET /api/sums" }] });
  expect(after.blocks.map(({ key, label }) => [key, label])).toEqual([["new-1", "GET /api/sums"]]);
});

test("Claude describes a block from the code that the user only added", () => {
  const page = { ...block("page:/orders", "page", "/orders"), isNew: false };
  const graph = { ...NOTHING, nodes: [{ id: "page:/orders" }] } as Graph;
  const design = toDesign({ ...sent, blocks: [totals, { ...page, purpose: "Shows totals" }] });
  const after = merge(fromDesign(design, graph, sent), sent, { ...sent, blocks: [totals, page] });
  expect(labels(after)).toEqual(["GET /api/totals: first", "/orders: Shows totals"]);
});

test("blocks without a name stay two blocks", () => {
  const draft = { ...EMPTY, blocks: [block("new-1", "endpoint", ""), block("new-2", "endpoint", "")] };
  expect(named(draft).blocks).toEqual([]);
  expect(merge(fromDesign(toDesign(named(draft)), NOTHING, named(draft)), named(draft), draft).blocks.map((b) => b.key)).toEqual(["new-1", "new-2"]);
});

const node = (id: string) => ({
  id, kind: id.split(":")[0] as "page", label: id.slice(id.indexOf(":") + 1), language: "tsx", location: { file: "", line: 1 }, end: 2,
});

test("every link that changed can be seen", () => {
  const link = { from: "page:/a", to: "component:Banner", kind: "renders" as const, certainty: "proven" as const, evidence: [], change: "added" as const, shared: "Frame" };
  const review = { nodes: [node("page:/a"), node("component:Banner")], links: [link] };
  expect(withoutShared(without(review, visualOnly(review))).links).toEqual([link]);
  const unchanged = { ...review, links: [{ ...link, change: undefined }] };
  expect([...visualOnly(unchanged)]).toEqual(["component:Banner"]);
  expect([...visualOnly(unchanged, ["component:Banner"])]).toEqual([]);
});

const used = (agent: string, tool: string, file: string): Activity => ({ agent, type: "used", tool, target: `/w/${file}` });
const seen = (id: string, ...items: Activity[]) => {
  const [kind, label] = [id.slice(0, id.indexOf(":")), id.slice(id.indexOf(":") + 1)];
  return presence(items, plan(NOTHING, { title: "", goal: "", links: [], blocks: [{ kind: kind as "page", label, purpose: "" }] }), "/w").get(id);
};

test("agents are shown at the block whose name fits the file", () => {
  expect(seen("endpoint:POST /api/orders", used("a", "Edit", "blog/post.py"))).toBeUndefined();
  expect(seen("endpoint:GET /api/totals", used("a", "Read", "services/get_price.py"))).toBeUndefined();
  expect(seen("endpoint:GET /api/totals", used("a", "Edit", "app/routes/totals.py"))?.edits).toBe(1);
  expect(seen("page:/totals", used("a", "Write", "app/totals/page.tsx"))?.isNow).toBe(true);
});

test("an agent that only looks does not take over a block", () => {
  const items = [used("frontend", "Edit", "TotalsChart.tsx"), used("backend", "Read", "TotalsChart.tsx")];
  const expected = { agent: "frontend", verb: "editing", isNow: true, edits: 1 } as const;
  expect(seen("component:TotalsChart", ...items)).toEqual(expected);
  expect(seen("component:TotalsChart", ...items, used("backend", "Edit", "db.py"))).toEqual(expected);
});

test("comments tell the agent which line they are about", () => {
  const text = instruction([
    { id: "1", file: "a.ts", line: 4, code: "+  const x = 1;", text: "Rename this " },
    { id: "2", file: "a.ts", line: 9, code: "-check();", text: "Why is this gone?" },
    { id: "3", file: "b.ts", line: 2, code: "+", text: "One line too many" },
  ]);
  expect(text).toContain("1. a.ts:4 `const x = 1;`\nRename this\n\n");
  expect(text).toContain("2. a.ts, before line 9, about the removed line `check();`\nWhy is this gone?");
  expect(text).toEndWith("3. b.ts:2\nOne line too many");
});

test("blocks are sorted by what they are about", () => {
  const node = (kind: NodeKind, label: string, file = "a.tsx"): GraphNode => ({ id: `${kind}:${label}`, kind, label, language: "ts", location: { file, line: 1 }, end: 2 });
  const link = (from: string, kind: GraphLink["kind"], to: string): GraphLink => ({ from, kind, to, certainty: "proven", evidence: [] });
  const nodes = [
    node("table", "item"), node("table", "user"),
    node("endpoint", "GET /api/v1/items"), node("endpoint", "GET /api/v1/users"), node("endpoint", "GET /api/v1/users/me"), node("endpoint", "POST /api/v1/login/access-token"),
    node("page", "/items"), node("page", "/admin"), node("page", "/login"), node("page", "/reset-password"), node("page", "/"), node("page", "/app.shop.com/[team]/items"),
    node("component", "UsersTable"), node("component", "Rows"), node("component", "Menu"), node("component", "Banner"), node("component", "ItemForm"),
  ];
  const found = flows({ nodes, links: [
    link("page:/admin", "renders", "component:Rows"), link("component:Rows", "http", "endpoint:GET /api/v1/users"), link("component:Rows", "http", "endpoint:GET /api/v1/users/me"),
    link("page:/items", "renders", "component:Menu"), link("page:/admin", "renders", "component:Menu"), link("page:/items", "renders", "component:Banner"),
  ] });
  const of = (flow: string) => nodes.filter((node) => found.get(node.id) === flow).map((node) => node.label);
  expect(of("Items")).toEqual(["item", "GET /api/v1/items", "/items", "/app.shop.com/[team]/items", "Banner", "ItemForm"]);
  expect(of("Users")).toEqual(["user", "GET /api/v1/users", "/admin", "UsersTable", "Rows"]);
  expect(of("Account")).toEqual(["GET /api/v1/users/me", "POST /api/v1/login/access-token", "/login", "/reset-password"]);
  expect(of("Shared")).toEqual(["Menu"]);
  expect(of("Home")).toEqual(["/"]);
});

test("a map has no blocks on top of each other", async () => {
  const nodes = Array.from({ length: 12 }, (_, index): GraphNode => ({ id: `endpoint:GET /items/${"x".repeat(index)}`, kind: "endpoint", label: `GET /items/${"x".repeat(index)}`, language: "ts", location: { file: "a.ts", line: 1 }, end: 2 }));
  const { blocks, cells } = await matrix({ nodes, links: [] }, () => ({ width: 100, height: 50 }));
  const boxes = [...blocks.values()];
  const cell = cells[0];
  expect(boxes).toHaveLength(12);
  for (const a of boxes) {
    expect(a.x >= cell.x && a.y >= cell.y && a.x + a.width <= cell.x + cell.width && a.y + a.height <= cell.y + cell.height).toBe(true);
    for (const b of boxes) expect(a === b || a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
  }
});
