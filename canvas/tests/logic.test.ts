import { expect, test } from "bun:test";
import type { Activity, Design, Graph, GraphLink, GraphNode, NodeKind } from "../src/api";
import { addBlock, changeBlock, connect, editBlock, nameProblem, planned, removeBlock } from "../src/design/model";
import { flows } from "../src/flows";
import { matrix } from "../src/matrix";
import { instruction } from "../src/notes";
import { plan, presence } from "../src/presence";
import { visualOnly, without, withoutShared } from "../src/simplify";

const NOTHING: Graph = { nodes: [], links: [], unresolved: [] };
const inCode = (kind: NodeKind, label: string): GraphNode => ({ id: `${kind}:${label}`, kind, label, language: "ts", location: { file: "a.ts", line: 1 }, end: 2 });
const CODE: Graph = { ...NOTHING, nodes: [inCode("table", "orders"), inCode("endpoint", "GET /orders")] };
const EMPTY: Design = { title: "", goal: "", blocks: [], links: [] };

test("a new name reaches the links of a block, and has to be free", () => {
  const { design, id } = addBlock(EMPTY, CODE, "endpoint", "Orders");
  const linked = connect(design, CODE, "table:orders", id);
  const renamed = editBlock(linked, id, { label: "GET /totals" });
  expect(renamed.links).toEqual([{ from: "endpoint:GET /totals", to: "table:orders", kind: "reads" }]);
  expect(nameProblem(renamed, CODE, "endpoint:GET /totals", "GET /orders")).toContain("already");
  expect(nameProblem(renamed, CODE, "endpoint:GET /totals", "totals")).toContain("such as");
  expect(nameProblem(renamed, CODE, "endpoint:GET /totals", "GET /totals")).toBeUndefined();
});

test("two new blocks never get the same name", () => {
  const first = addBlock(EMPTY, CODE, "page", "");
  const second = addBlock(first.design, CODE, "page", "");
  expect(new Set(second.design.blocks.map((block) => block.label)).size).toBe(2);
});

test("only links that can exist are drawn", () => {
  const { design, id } = addBlock(EMPTY, CODE, "page", "");
  expect(connect(design, CODE, id, "table:orders").links).toEqual([]);
  const once = connect(design, CODE, id, "endpoint:GET /orders");
  expect(connect(once, CODE, "endpoint:GET /orders", id).links).toHaveLength(1);
});

test("leaving a block of the code as it is keeps the links of others to it", () => {
  const { design, id } = addBlock(EMPTY, CODE, "page", "");
  const changed = connect(changeBlock(design, CODE.nodes[1] as GraphNode), CODE, id, "endpoint:GET /orders");
  expect(removeBlock(changed, CODE, "endpoint:GET /orders").links).toHaveLength(1);
  expect(removeBlock(changed, CODE, id).links).toHaveLength(0);
});

test("the map shows what a design adds and changes, in the row it was put in", async () => {
  const added = addBlock(changeBlock(EMPTY, CODE.nodes[1] as GraphNode), CODE, "component", "order");
  const graph = planned(CODE, added.design);
  expect(graph.nodes.map((node) => node.change)).toEqual([undefined, "to-change", "to-add"]);
  expect(flows(graph).get(added.id)).toBe("Orders");
  const { cells } = await matrix(graph, () => ({ width: 100, height: 50 }), true);
  expect(cells.map((cell) => cell.count)).toEqual([0, 1, 1, 1]);
});

test("a planned link does not move what exists to another row", () => {
  const code = {
    ...CODE,
    nodes: [node("endpoint:GET /folders"), node("endpoint:GET /links"), node("component:FolderCard"), node("page:/folders"), node("page:/links")],
    links: [],
  };
  const design = connect(changeBlock(EMPTY, code.nodes[2] as GraphNode), code, "component:FolderCard", "endpoint:GET /links");
  expect(flows(code).get("component:FolderCard")).toBe("Folders");
  expect(flows(planned(code, design)).get("component:FolderCard")).toBe("Folders");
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
