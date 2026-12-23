import { countOf, holesIn, kindOf } from "../src/net";
import { storyOf } from "../src/story";
import { nowOf, waitsFor } from "../src/speeds";
import { brokenTest } from "../src/verdict";
import { about, inOrder, standingOf } from "../src/promises";
import { differences } from "../src/differences";
import { obstaclesOf, requestFor } from "../src/hindering";
import { fit, wordsOf } from "../src/fit";
import { layout } from "../src/layout";
import { compare, groupsOf, pointsOf } from "../src/attempts";
import { componentsOf, describePick, titleOf } from "../src/point";
import { blocksOn, fitsName, nearTo, trailsOf } from "../src/trail";
import { onlyNew } from "../src/since";
import { newsIn } from "../src/news";
import type { Task } from "../src/tasks";
import { describe, expect, test } from "bun:test";
import type { Activity, Change, Design, Graph, GraphLink, GraphNode, Known, NodeKind, Proof, Results, Run, State } from "../src/api";
import { addBlock, changeBlock, connect, differs, editBlock, nameProblem, planned, refusal, removeBlock } from "../src/design/model";
import { estimate } from "../src/design/estimate";
import { flows } from "../src/flows";
import { folderMap, foldersOf } from "../src/folders";
import { marksOf } from "../src/marks";
import { matrix } from "../src/matrix";
import { instruction } from "../src/notes";
import { plan, presence, touched } from "../src/presence";
import { tasksOf } from "../src/tasks";
import { heatIn } from "../src/marks";
import { verdictOf } from "../src/verdict";
import { ago } from "../src/ago";
import { worksIn } from "../src/works";
import { weightsOf } from "../src/weights";
import { visualOnly, without, withoutShared } from "../src/simplify";
import { exampleOf } from "../src/trail";
import { blamed, codeChange, dotsOf } from "../src/speeds";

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
  const { cells } = matrix(graph, () => ({ width: 100, height: 50 }), true);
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

test("work that nobody drew marks the blocks of the files it changes", () => {
  const block = (id: string, file: string): GraphNode => ({ ...inCode("page", id), id, location: { file, line: 1 } });
  const graph = { nodes: [block("a", "a.tsx"), ...["b", "c", "d", "e"].map((id) => block(id, "many.tsx"))], links: [] };
  const shown = touched(graph, [used("x", "Edit", "a.tsx"), used("x", "Edit", "many.tsx")], "/w");
  expect(shown.nodes.filter(({ change }) => change).map(({ id }) => id)).toEqual(["a"]);
  expect(touched(graph, [used("x", "Read", "a.tsx")], "/w").nodes.some(({ change }) => change)).toBe(false);
});

test("setup only calls something proven that fastproj has done", () => {
  const facts = { toml: "x", problem: null, services: ["api", "web"], containers: ["db"], browser_tests: [], way_in: "demo" as const, is_committed: false };
  expect(worksIn(facts, 3).map(({ isGood }) => isGood)).toEqual([true, true, false, false]);
  expect(worksIn(facts, 0)[0]).toMatchObject({ isGood: false, note: expect.stringContaining("api and web, with db") });
  const [start, wayIn] = worksIn({ ...facts, way_in: "unknown" }, 0, "/login");
  expect([start?.isGood, wayIn?.note.includes("/login")]).toEqual([true, true]);
  expect(worksIn({ ...facts, way_in: "unknown", is_committed: true }, 3).filter(({ ask }) => ask)).toHaveLength(1);
});

test("a button that only opens something leads to what it opens", () => {
  const link = (from: string, to: string, kind: GraphLink["kind"]): GraphLink => ({ from, to, kind, certainty: "proven", evidence: [] });
  const graph = { nodes: [], links: [
    link("page:/links", "component:CreateLinkButton", "renders"), link("page:/links", "component:LinkBuilder (ui/links)", "renders"), link("page:/links", "component:Help", "renders"),
    link("component:CreateLinkButton", "endpoint:POST /api/billing", "http"), link("component:LinkBuilder (ui/links)", "endpoint:POST /api/links", "http"), link("component:Help", "endpoint:GET /api/help", "http"),
  ] };
  expect(fitsName("component:CreateLinkButton", trailsOf(graph, "component:CreateLinkButton").ends[0]!)).toBe(false);
  expect(nearTo(graph, "component:CreateLinkButton").map(({ id, end }) => [id, end.via])).toEqual([["component:LinkBuilder (ui/links)", "endpoint:POST /api/links"]]);
});

test("a table without a row of its own goes to the row that its last word names", () => {
  const nodes = [...["GET /domains", "POST /domains", "GET /orders", "POST /orders"].map((label) => inCode("endpoint", label)), ...["domains", "default_domains", "order_domains", "zebra"].map((label) => inCode("table", label))];
  const found = flows({ nodes, links: [] });
  expect(["default_domains", "order_domains", "zebra"].map((table) => found.get(`table:${table}`))).toEqual(["Domains", "Domains", "Other"]);
});

test("a page weighs what it asks for when it opens", () => {
  const link = (from: string, to: string, kind: GraphLink["kind"], shared?: string): GraphLink => ({ from, to, kind, certainty: "proven", evidence: [], ...(shared && { shared }) }) as GraphLink;
  const graph = { nodes: [inCode("page", "/a"), inCode("page", "/b"), inCode("page", "/c")], links: [
    link("page:/a", "component:List", "renders"), link("component:List", "endpoint:GET /items", "http"), link("component:List", "endpoint:DELETE /items", "http"), link("endpoint:GET /items", "table:item", "reads"),
    link("page:/b", "component:List", "renders"), link("page:/b", "endpoint:GET /users", "http"), link("page:/c", "endpoint:GET /me", "http", "useSession"),
  ] };
  const opened = { nodes: [inCode("page", "/a")], links: [
    link("page:/a", "component:List", "renders"), link("component:List", "endpoint:GET /items", "http"), link("component:List", "component:ExportModal (items)", "renders"),
    link("component:ExportModal (items)", "component:Formats", "renders"), link("component:Formats", "endpoint:GET /formats", "http"), link("component:Formats", "endpoint:GET /items", "http"),
    { ...link("component:List", "component:Builder", "renders"), in_dialog: true }, link("component:Builder", "endpoint:GET /tags", "http"),
  ] };
  expect(weightsOf(opened).map(({ asks, later }) => [asks, later])).toEqual([[["GET /items"], ["GET /formats", "GET /tags"]]]);
  expect(weightsOf(graph).map(({ page, asks, tables }) => [page, asks, tables])).toEqual([["/b", ["GET /items", "GET /users"], 1], ["/a", ["GET /items"], 1]]);
});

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
  const { blocks, cells } = matrix({ nodes, links: [] }, () => ({ width: 100, height: 50 }));
  const boxes = [...blocks.values()];
  const cell = cells[0];
  expect(boxes).toHaveLength(12);
  for (const a of boxes) {
    expect(a.x >= cell.x && a.y >= cell.y && a.x + a.width <= cell.x + cell.width && a.y + a.height <= cell.y + cell.height).toBe(true);
    for (const b of boxes) expect(a === b || a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
  }
});

test("large folders are split up, and small ones stay together", () => {
  const many = (folder: string, count: number) => Array.from({ length: count }, (_, index) => `${folder}/${index}.ts`);
  const found = foldersOf([...many("web/src/pages", 20), ...many("web/src/ui", 15), "web/src/lib/a.ts", "web/src/main.ts", ...many("api", 4), "build.ts"]);
  expect(found.get("web/src/pages/3.ts")).toBe("web/src/pages");
  expect(found.get("web/src/ui/3.ts")).toBe("web/src/ui");
  // One file is not worth a box.
  expect(found.get("web/src/lib/a.ts")).toBe("web/src");
  expect(found.get("web/src/main.ts")).toBe("web/src");
  expect(found.get("api/0.ts")).toBe("api");
  expect(found.get("build.ts")).toBe("");
});

test("files of a folder are in its box, and boxes do not overlap", async () => {
  const nodes = ["a", "a", "a", "b", "b", "b", "b"].map((folder, index): GraphNode => ({ ...inCode("module", `${folder}/${index}.ts`), location: { file: `${folder}/${index}.ts`, line: 1 } }));
  const { cells, blocks, cellOf } = folderMap({ nodes, links: [] });
  expect(cells.length).toBe(2);
  for (const node of nodes) {
    const [block, cell] = [blocks.get(node.id), cells.find(({ id }) => id === cellOf.get(node.id))];
    if (!block || !cell) throw new Error(`${node.id} has no place`);
    expect(block.x >= cell.x && block.y >= cell.y && block.x + block.width <= cell.x + cell.width && block.y + block.height <= cell.y + cell.height).toBe(true);
  }
  const [one, two] = cells;
  if (one && two) expect(one.x + one.width <= two.x || two.x + two.width <= one.x || one.y + one.height <= two.y || two.y + two.height <= one.y).toBe(true);
});

test("what needs the user comes first, and old reviews of the same code are finished", () => {
  const run = (id: string, created_at: number, state: State, more: Partial<Run> = {}) => ({ id, created_at, state, design: { ...EMPTY, title: id }, progress: [], checks: [], source: null, ...more }) as unknown as Run;
  const branch = { source: { type: "local", branch: "wording" } } as const;
  const tasks = tasksOf([
    run("ready", 5, { name: "ready" }), run("merged", 6, { name: "ready" }, { is_merged: true }), run("working", 1, { name: "working", process: null, from: 0 }),
    run("old", 2, { name: "needs-you", reason: "a check" }, branch), run("new", 3, { name: "needs-you", reason: "a check\nand more" }, branch),
    run("ticket", 9, { name: "ready" }, { part: { feature: "f", ticket: 1 } }),
  ], []);
  expect(tasks.map(({ id, group }) => `${id} ${group}`)).toEqual(["new needs-you", "working working", "ready ready", "merged finished", "old finished"]);
  expect(tasks[0]?.note).toBe("a check");
});

test("a box says what changed in it, and which blocks can notice that", () => {
  const node = (label: string, change: Change) => ({ ...inCode("page", label), location: { file: `${label}.ts`, line: 1 }, end: 9, change });
  const nodes = [node("a", "added"), node("b", "changed"), node("c", "same"), node("d", "same")];
  const areas = new Map([["page:a", "one"], ["page:b", "one"], ["page:c", "one"], ["page:d", "two"]]);
  const finding = { file: "b.ts", line: 4, severity: "bug", title: "", why: "", fix: "", status: "open" } as const;
  expect([...marksOf(nodes, areas, [finding], new Set(["page:b", "page:c"]))]).toEqual([["one", { added: 1, changed: 1, problem: 1, reached: 1 }]]);
});

test("news is what became ready or needs the user since the last look", () => {
  const task = (id: string, group: Task["group"], note = ""): Task => ({ id, title: id, group, note, created: 0, route: { type: "run", id } });
  const before = [task("a", "working"), task("b", "needs-you", "Ticket 1"), task("c", "ready"), task("d", "needs-you", "same")];
  const now = [task("a", "ready"), task("b", "needs-you", "Ticket 2"), task("c", "ready"), task("d", "needs-you", "same"), task("e", "working"), task("f", "needs-you")];
  expect(newsIn(before, now).map(({ id }) => id)).toEqual(["a", "b", "f"]);
  expect(newsIn(now, now)).toEqual([]);
});

test("a second look only marks what is new", () => {
  const node = (label: string, change: Change) => ({ ...inCode("component", label), change });
  const review = { nodes: [node("A", "added"), node("B", "changed"), node("C", "removed"), node("D", "removed")], links: [], files: [], reached: [] };
  const news = { since: 0, nodes: { "component:A": "changed" as const, "component:D": "removed" as const }, links: [], files: [{ file: "a.ts", patch: "" }] };
  const shown = onlyNew(review, news);
  expect(shown.nodes.map(({ label, change }) => `${label} ${change}`)).toEqual(["A changed", "B same", "D removed"]);
  expect(shown.files).toBe(news.files);
});

test("a trail goes from each page to each table through a block, and not through a login check", () => {
  const link = (from: string, to: string, kind: GraphLink["kind"], shared?: string): GraphLink => ({ from, to, kind, certainty: "proven", evidence: [], shared });
  const graph = { nodes: [], links: [
    link("page:/a", "component:List", "renders"), link("page:/b", "component:Box", "renders"), link("component:Box", "component:List", "renders"),
    link("component:List", "endpoint:GET /x", "http"), link("endpoint:GET /x", "table:x", "reads"), link("endpoint:GET /x", "table:user", "reads", "login"),
    link("component:List", "endpoint:POST /x", "http"), link("endpoint:POST /x", "table:x", "writes"),
  ] };
  const { starts, ends } = trailsOf(graph, "component:List");
  expect(starts.map(({ id, trail }) => `${id} ${trail.length}`)).toEqual(["page:/a 1", "page:/b 2"]);
  expect(ends.map(({ key }) => key)).toEqual(["reads endpoint:GET /x table:x", "writes endpoint:POST /x table:x"]);
  expect(blocksOn([...(starts[1]?.trail ?? []), ...(ends[0]?.trail ?? [])], "component:List")).toEqual(["page:/b", "component:Box", "component:List", "endpoint:GET /x", "table:x"]);
  expect(trailsOf(graph, "table:x").starts.map(({ key, trail }) => `${key} ${trail.length} ${trail.at(-1)?.from}`)).toEqual([
    "reads page:/a 3 endpoint:GET /x", "reads page:/b 4 endpoint:GET /x", "writes page:/a 3 endpoint:POST /x", "writes page:/b 4 endpoint:POST /x",
  ]);
});

test("what the user points at is traced to the nearest component of the project", () => {
  const pick = { path: "/items", markup: "<button>", text: "Add", components: ["Primitive.button", "Button", "AddItem", "ItemsPage", "Router"] };
  const nodes = [inCode("component", "ItemsPage"), inCode("component", "Other"), inCode("component", "Button"), inCode("component", "AddItem"), inCode("page", "Router"), inCode("endpoint", "POST /items")];
  const links = (from: string, to: string, kind: GraphLink["kind"]): GraphLink => ({ from, to, kind, certainty: "proven", evidence: [] });
  const graph = { nodes, links: [links("component:AddItem", "endpoint:POST /items", "http"), links("component:ItemsPage", "component:AddItem", "renders"), links("component:AddItem", "component:Button", "renders")] };
  const found = componentsOf(pick, graph);
  // A button that everything shares comes last, although it is the nearest.
  expect(found.map(({ label }) => label)).toEqual(["AddItem", "ItemsPage", "Button"]);
  expect(describePick(pick, found[0], found)).toContain("in the component AddItem in a.ts:1\n- It is drawn by Button in a.ts:1");
  expect(describePick({ ...pick, text: "" }, undefined, found)).toEndWith("- Element: <button>");
  expect(titleOf("Make it red. And larger")).toBe("Make it red");
  expect(titleOf("word ".repeat(30)).length).toBeLessThanOrEqual(60);
});

test("attempts at the same thing are one task until one is kept, and the best numbers are marked", () => {
  const run = (number: number, state: State["name"], after: number, more: Partial<Run> = {}, isDropped = false) => ({
    id: `r${number}`, created_at: number, state: { name: state }, design: { ...EMPTY, title: "Faster" }, progress: [], checks: [], source: null, review_usd: 0, effort: { cost_usd: number },
    attempt: { group: "g", number, way: "", measure: { command: "bench", is_lower_better: true, target: null }, is_dropped: isDropped }, measured: { before: [9, 9, 9], after: [after, after, after] }, ...more,
  }) as unknown as Run;
  // The second has the lowest number, but it does not work.
  const runs = [run(3, "ready", 5), run(1, "ready", 7), run(2, "needs-you", 1)];
  expect(tasksOf(runs, []).map(({ id, group }) => [id, group])).toEqual([["g", "ready"]]);
  expect(tasksOf([...runs, run(4, "working", 1)], [])[0]?.note).toBe("3 of 4 ways done");
  const [group] = groupsOf(runs);
  expect(group?.runs.map(({ id }) => id)).toEqual(["r1", "r2", "r3"]);
  const [measured, cost] = compare(group?.runs ?? [], new Map());
  expect(measured?.name).toBe("Measured (before: 9)");
  expect(measured?.cells.map(({ isBest }) => isBest)).toEqual([false, false, true]);
  expect(cost?.cells[0]).toEqual({ text: "$1.00", isBest: true });
  const speeds = (times: number[]) => new Map(times.map((shown, index) => [`r${index + 1}`, { report: { pages: [{ path: "/", after: { result: "shown", shown } }], code: {} } } as unknown as Results]));
  const best = (times: number[]) => compare([run(1, "ready", 1), run(2, "ready", 1), run(3, "ready", 1)], speeds(times)).find(({ name }) => name.startsWith("/ "))?.cells.map(({ isBest }) => isBest);
  // Small differences are chance.
  expect(best([76, 80, 90])).toEqual([false, false, false]);
  expect(best([76, 80, 140])).toEqual([true, true, false]);
  const kept = [run(1, "ready", 7, {}, true), run(3, "ready", 5)];
  expect(tasksOf(kept, []).map(({ id }) => id)).toEqual(["r3"]);
  expect(tasksOf([run(1, "ready", 7, { is_merged: true }), run(2, "ready", 5)], []).map(({ id }) => id)).toEqual(["r1"]);
});

test("connected blocks go from left to right, and nothing lies on something else", () => {
  const at = (id: string) => ({ id, width: 100, height: 40 });
  // Two chains that meet, a circle, a block that uses itself, and blocks on their own.
  const links = [["a", "b"], ["b", "d"], ["c", "d"], ["d", "e"], ["x", "y"], ["y", "z"], ["z", "x"], ["s", "s"], ["a", "gone"]].map(([from = "", to = ""]) => ({ from, to }));
  const ids = ["a", "b", "c", "d", "e", "x", "y", "z", "s", "1", "2", "3"];
  const boxes = layout(ids.map(at), links);
  const box = (id: string) => boxes.get(id) ?? { x: NaN, y: NaN, width: 0, height: 0 };
  expect(boxes.size).toBe(ids.length);
  for (const [from, to] of [["a", "b"], ["b", "d"], ["c", "d"], ["d", "e"]] as const) expect(box(from).x + 100).toBeLessThan(box(to).x);
  // Next to the one that uses it, not at the far left.
  expect(box("c").x).toBe(box("b").x);
  const all = [...boxes.values()];
  for (const a of all) for (const b of all) expect(a === b || a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
  // A long chain does not run out of room to call itself.
  const long = Array.from({ length: 20_000 }, (_, index) => String(index));
  expect(layout(long.map(at), long.slice(1).map((to, index) => ({ from: String(index), to }))).size).toBe(20_000);
});

test("search puts the nearest name first", () => {
  const found = (text: string, names: string[]) => names.flatMap((name) => { const own = fit(name, text.split(" ")); return own === undefined ? [] : [{ name, own }]; }).sort((a, b) => a.own - b.own).map(({ name }) => name);
  expect(found("item", ["EditItem", "ItemsTable", "Submitemail", "item", "User"])).toEqual(["item", "ItemsTable", "EditItem", "Submitemail"]);
  // Every word has to be there, in any order.
  expect(found("table item", ["ItemsTable", "UsersTable", "item"])).toEqual(["ItemsTable"]);
});

test("a map with many rows gets wide enough for a window", () => {
  const nodes = Array.from({ length: 30 }, (_, row) => Array.from({ length: 24 }, (_, index): GraphNode => ({ id: `${row} ${index}`, kind: index < 12 ? "component" : "endpoint", label: index < 12 ? `Thing${row}Part${index}` : `GET /api/thing${row}/${index}`, location: { file: `api/thing${row}.ts`, line: 1 }, end: 2 } as GraphNode))).flat();
  const { rows } = matrix({ nodes, links: [] }, () => ({ width: 200, height: 60 }), false);
  const [width, height] = [Math.max(...rows.map((row) => row.width)), Math.max(...rows.map((row) => row.y + row.height))];
  expect(rows.length).toBeGreaterThan(20);
  expect(width / height).toBeGreaterThan(1);
});

test("rounds follow the best number so far", () => {
  const round = (number: number, after: number, name: string) => ({ attempt: { number }, measured: { before: [100, 100, 100], after: [after, after, after] }, state: { name } }) as unknown as Run;
  const points = pointsOf([round(1, 80, "ready"), round(2, 95, "needs-you"), round(3, 60, "ready")]);
  expect(points.map(({ value, best, isBetter }) => [value, best, isBetter])).toEqual([[100, 100, true], [80, 80, true], [95, 80, false], [60, 60, true]]);
  expect(pointsOf([])).toEqual([]);
});

test("a speed history leaves out what could not be measured, and names every commit that can be to blame", () => {
  const commits = ["a", "b", "c", "d"].map((id) => ({ id, subject: id.toUpperCase(), at: 0 }));
  const shown = { result: "shown" as const, shown: 100, range: [90, 110] as [number, number], requests: {} };
  const points = { a: { pages: { "/": shown }, problem: null }, b: { pages: {}, problem: "no" }, d: { pages: { "/": { result: "failed" as const, problem: "no" } }, problem: null }, c: { pages: { "/": shown }, problem: null } };
  expect(dotsOf({ commits, points }, "/").map(({ place, subject }) => [place, subject])).toEqual([[0, "A"], [2, "C"]]);
  expect(blamed({ commits }, { from: "a", to: "c" }).map(({ id }) => id)).toEqual(["b", "c"]);
  expect([codeChange(100, 105), codeChange(100, 150), codeChange(0, 150)]).toEqual([undefined, 0.5, undefined]);
});

describe("differences", () => {
  const paint = (width: number, height: number, ...boxes: [number, number, number, number][]) => {
    const data = new Uint8ClampedArray(width * height * 4).fill(255);
    for (const [x, y, w, h] of boxes) for (let row = y; row < y + h; row += 1) data.fill(0, (row * width + x) * 4, (row * width + x + w) * 4);
    return { width, height, data };
  };
  const heading: [number, number, number, number] = [0, 0, 60, 10];
  test("the same picture has none", () => {
    expect(differences(paint(200, 100, heading), paint(200, 100, heading))).toEqual({ before: [], after: [] });
  });
  test("two changes far from each other are framed apart", () => {
    const { after } = differences(paint(200, 200, heading), paint(200, 200, heading, [16, 40, 16, 8], [160, 160, 24, 16]));
    expect(after).toHaveLength(2);
    expect(after[0]).toMatchObject({ x: 160, width: 24 });
  });
  test("what only moved down does not count", () => {
    const below = (shift: number): [number, number, number, number] => [0, 100 + shift, 200, 20];
    const { before, after } = differences(paint(200, 200, heading, below(0)), paint(200, 240, heading, [40, 50, 24, 16], below(40)));
    expect(before).toEqual([]);
    expect(after).toHaveLength(1);
    expect(after[0]?.y).toBeLessThanOrEqual(50);
    expect((after[0]?.y ?? 0) + (after[0]?.height ?? 0)).toBeLessThan(100);
  });
});

test("what moved within a page of the same height is not framed", () => {
  const paint = (...boxes: [number, number, number, number][]) => {
    const data = new Uint8ClampedArray(200 * 200 * 4).fill(255);
    for (const [x, y, w, h] of boxes) for (let row = y; row < y + h; row += 1) data.fill(0, (row * 200 + x) * 4, (row * 200 + x + w) * 4);
    return { width: 200, height: 200, data };
  };
  const { before, after } = differences(paint([80, 80, 40, 30]), paint([80, 110, 40, 30], [0, 20, 30, 10]));
  expect(before).toEqual([]);
  expect(after).toEqual([{ x: 0, y: 20, width: 30, height: 10 }]);
});

test("an obstacle that one page had before is not blamed on the change", () => {
  const pale = { kind: "contrast" as const, what: "Save", detail: "", is_only_on_phone: false };
  const { made, old } = obstaclesOf([
    { path: "/a", obstacles: [{ ...pale, was_there: false }, { ...pale, what: "New", was_there: false }] },
    { path: "/b", obstacles: [{ ...pale, was_there: true }] },
  ]);
  expect(made.map(({ obstacle }) => obstacle.what)).toEqual(["New"]);
  expect(old[0]?.paths).toEqual(["/a", "/b"]);
  expect(requestFor(made)).toContain("New. Page: /a");
});

test("what needs somebody comes first among the promises", () => {
  const known = (says: string, verdict: Proof["verdict"] | null, more: Partial<Known> = {}, noticed: boolean[] = [true]) => ({
    id: says, says, about: [{ name: "f", location: { file: "a.py", line: 10 }, end: 20 }], is_current: true,
    proof: verdict && { verdict, detail: "", example: null, mistakes: noticed.map((is_noticed) => ({ file: "a.py", line: 11, was: "<", now: ">", is_noticed })) }, ...more,
  }) as Known;
  const all = [known("holds", "proven"), known("old", "proven", { is_current: false }), known("empty", "proven", {}, [false, false]), known("new", null), known("wrong", "broken")];
  expect(inOrder(all).map(({ says }) => says)).toEqual(["wrong", "empty", "old", "new", "holds"]);
  expect(standingOf(all[2]?.proof ?? null, true).words).toBe("Proven, but says too little");
  expect(about(all, [{ file: "a.py", line: 1, end: 9 }, { file: "b.py", line: 10, end: 20 }])).toEqual([]);
  expect(about(all, [{ file: "a.py", line: 20, end: 40 }])).toHaveLength(5);
});

test("a verdict names the worst problem, whatever the checks say", () => {
  const digest = { is_unread: false, summary: "", bugs: 0, risks: 0, suggestions: 0, worst: null, cover: null, has_before: false, unseen: [] as string[], is_locked: false };
  const check = (name: string, more = {}) => ({ name, passed: false, failed_before: false, is_for_agent: true, output: "", ...more });
  const run = (more: object) => ({ state: { name: "ready" }, progress: [], checks: [check("npm run test", { passed: true })], digest, ...more }) as unknown as Run;
  const said = (more: object) => { const { title, why, next } = verdictOf(run(more)); return [title, why, next]; };
  expect(said({})).toEqual(["Ready to accept", "All checks pass, and the review found nothing wrong.", "accept"]);
  expect(said({ checks: [check("npm run test", { failed_before: true })] })[1]).toBe("Nothing new fails, and the review found nothing wrong.");
  const leak = { digest: { ...digest, bugs: 2, worst: "Everybody sees all items" } };
  expect(said({ ...leak, state: { name: "needs-you", reason: "Look at these checks: ruff" }, checks: [check("uv run ruff check (backend)")] })).toEqual(["Do not accept it yet", "Everybody sees all items, and 1 more bug", "ask"]);
  expect(said({ checks: [check("bun run test (frontend)")] })[1]).toBe("Tests fail in frontend");
  // A page that nobody could open is no reason to accept anything.
  expect(said({ digest: { ...digest, unseen: ["/items"], is_locked: true } })).toEqual(["Nobody has seen it yet", "fastproj could not open /items, because your app asks to sign in. Try it live before you accept it.", "read"]);
  expect(said({ digest: { ...digest, unseen: ["/items"], cover: 1 } })[2]).toBe("accept");
  // A check that failed before too can hide that nothing was tested.
  expect(said({ checks: [check("bun run test", { failed_before: true, output: "  1 failed\n  63 did not run\n" })] })).toEqual(["Hardly tested", "63 tests never ran, because something before them failed, also without this change. Try it live before you decide.", "read"]);
  expect(said({ checks: [check("bun run test", { failed_before: true, output: "  2 failed\n  62 passed" })] })[2]).toBe("accept");
  expect(said({ digest: { ...digest, is_unread: true } })[0]).toBe("Nobody has reviewed it");
  expect(said({ state: { name: "needs-you", reason: "No such file or directory (os error 2)" }, checks: [] })).toEqual(["It did not run", "A file or a program that it needs is missing.", "retry"]);
  expect(said({ checks: [check("something was built", { is_for_agent: false })] })).toEqual(["You have to decide", "It changed no code", "read"]);
});

test("following the data starts with what the block is named after", () => {
  const link = (from: string, to: string, kind: GraphLink["kind"]) => ({ from, to, kind, evidence: [] }) as unknown as GraphLink;
  const graph: Graph = { ...NOTHING, nodes: [inCode("page", "/items"), inCode("component", "DeleteItem"), inCode("endpoint", "DELETE /items/{id}"), inCode("endpoint", "GET /items"), inCode("table", "item"), inCode("table", "user")], links: [
    link("page:/items", "component:DeleteItem", "renders"), link("page:/items", "endpoint:GET /items", "http"), link("endpoint:GET /items", "table:item", "reads"),
    link("component:DeleteItem", "endpoint:DELETE /items/{id}", "http"), link("endpoint:DELETE /items/{id}", "table:item", "reads"), link("endpoint:DELETE /items/{id}", "table:user", "reads"), link("endpoint:DELETE /items/{id}", "table:item", "writes"),
  ] };
  expect(trailsOf(graph, "component:DeleteItem").ends[0]).toMatchObject({ id: "table:item", does: "writes", deed: "remove" });
  expect(exampleOf(graph, () => true)?.at(-1)?.to).toBe("table:item");
});

test("a folder is as urgent as its most urgent file", () => {
  expect([...heatIn(new Map([["a", 0.2], ["b", 1], ["c", 0.5]]), new Map([["a", "one"], ["b", "one"], ["c", "two"]]))]).toEqual([["one", 3], ["two", 2]]);
});

test("a time is told in the largest unit that fits", () => {
  expect([0, 61_000, 3 * 3_600_000, 26 * 3_600_000, 15 * 86_400_000].map((past) => ago(1e12 - past, 1e12))).toEqual(["just now", "1 minute ago", "3 hours ago", "1 day ago", "2 weeks ago"]);
});

test("a block that is added leaves the others where they are", () => {
  const node = (label: string, flow = "Items"): GraphNode => ({ id: `component:${label}`, kind: "component", label, flow, language: "tsx", location: { file: "a.tsx", line: 1 }, end: 2 });
  const nodes = ["A", "B", "C", "D"].map((label) => node(label));
  const link = (from: string, to: string) => ({ from: `component:${from}`, to: `component:${to}`, kind: "renders" as const, certainty: "proven" as const, evidence: [] });
  const size = () => ({ width: 100, height: 50 });
  const before = matrix({ nodes, links: [link("A", "B"), link("A", "C")] }, size, true);
  const inside = (map: typeof before) => Object.fromEntries(map.inside?.get("cell:Items:component") ?? []);
  // A new link and a new block would arrange everything anew.
  const after = matrix({ nodes: [...nodes, node("New")], links: [link("A", "B"), link("A", "C"), link("C", "D"), link("D", "New")] }, size, true, before);
  const { "component:New": fresh, ...others } = inside(after);
  expect(others).toEqual(inside(before));
  expect(fresh!.y).toBeGreaterThanOrEqual(Math.max(...Object.values(others).map(({ y, height }) => y + height)));
  // One that grows pushes what is below it, and nothing comes to lie on something else.
  const grown = Object.values(inside(matrix({ nodes, links: [] }, ({ label }) => (label === "B" ? { width: 180, height: 120 } : size()), true, before)));
  for (const [index, a] of grown.entries()) for (const b of grown.slice(index + 1)) {
    expect(a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
  }
});

test("a design says why something cannot be connected, and what changed in it", () => {
  expect(refusal("table:item", "component:ItemList")).toBe("A screen reaches a table through an endpoint. Connect ItemList to an endpoint, and the endpoint to item.");
  expect(refusal("page:/a", "component:B")).toBe("These two are connected already.");
  const block = (label: string, purpose = "") => ({ kind: "component" as const, label, flow: "", purpose, inputs: "", outputs: "", rules: [], acceptance: [], promises: [] });
  const design = (...blocks: ReturnType<typeof block>[]) => ({ title: "", goal: "", blocks, links: [] });
  expect(differs(design(block("A"), block("B")), design(block("A"), block("B", "counts"), block("C")))).toEqual(["component:B", "component:C"]);
});

test("the price of tickets comes from what earlier tasks have cost", () => {
  const run = (cost_usd: number, more: object = {}) => ({ state: { name: "ready" }, source: null, review_usd: 0.5, effort: { cost_usd, is_partial: false }, ...more }) as unknown as Run;
  expect(estimate([run(1), run(2)], 4)).toBeUndefined();
  expect(estimate([run(0.5), run(1), run(1.5), run(2), run(9), run(50, { source: { type: "local" } })], 4)).toBe("$6 to $10");
});

test("small words do not keep a search from finding something", () => {
  expect(wordsOf("Delete an item")).toEqual(["delete", "item"]);
  expect(wordsOf("a")).toEqual(["a"]);
});

test("the safety net counts what each check stopped, and finds parts that nothing checks", () => {
  const stop = (kind: "check" | "review", name: string) => ({ run: "a", title: "A", at: 1, by: { kind, name }, times: 1, said: "" });
  const count = countOf([stop("check", "bun run lint (web)"), stop("check", "bun run lint (web)"), stop("review", "bun run lint (web)")]);
  expect(count("bun run lint (web)")).toBe(2);
  expect(count("bun run build (web)")).toBe(0);
  const part = (dir: string, files: number, ...names: string[]) => ({ dir, files, checks: names.map((name) => ({ name, is_after_every_edit: false })) });
  expect(holesIn({ parts: [part("web", 90, "bun run lint (web)", "bun run build (web)"), part("api", 9, "uv run pytest (api)", "uv run ruff check (api)"), part("scripts", 2)] }))
    .toEqual([{ dir: "web", files: 90, missing: ["tests"] }]);
  expect(["cargo check --quiet", "npm run latest", "tsc -p .", "pnpm run check-types (ui)"].map(kindOf)).toEqual(["types", "other", "types", "types"]);
});

test("the newest number of each page counts, and the slowest page comes first", () => {
  const speed = (shown: number, requests = {}) => ({ shown, range: [shown, shown] as [number, number], requests, code: 0 });
  const commits = [{ id: "a", subject: "", at: 10 }, { id: "b", subject: "", at: 20 }];
  const shown = (ms: number) => ({ result: "shown" as const, ...speed(ms) });
  const points = { a: { pages: { "/": shown(100), "/old": shown(50) }, problem: null }, b: { pages: { "/": shown(300) }, problem: null } };
  const seen = { "/": { speed: speed(1), at: 99_000, title: "T" }, "/old": { speed: speed(700), at: 15_000, title: "T" } };
  const now = nowOf({ commits, points, seen, pages: ["/", "/old", "/never"] });
  expect(now.map(({ page, speed, task }) => [page, speed.shown, task])).toEqual([["/old", 700, "T"], ["/", 300, undefined]]);
  expect(waitsFor(speed(400, { "/api/a": 10, "/api/b": 200 }))).toEqual({ path: "/api/b", ms: 200 });
  expect(waitsFor(speed(400, { "/api/a": 10 }))).toBeUndefined();
});

test("a broken test is called by its name", () => {
  const output = "These tests passed before:\n[chromium] › tests/items.spec.ts › Item tags › Switching tags returns to the first page\ntests/test_a.py::test_b\n\nThe other 2 failed before as well.";
  expect(brokenTest({ name: "bun run test (frontend)", output })).toBe("The test “Switching tags returns to the first page” fails now in frontend, and 1 more test");
  expect(brokenTest({ name: "bun run test (frontend)", output: "2 failed" })).toBeUndefined();
});

test("while an agent works, its story is told without the names of tools", () => {
  const used = (tool: string, target: string): Activity => ({ type: "used", agent: null, tool, target });
  const story = storyOf([used("Read", "/w/a.ts"), { type: "said", agent: null, text: "I see." }, used("Edit", "/w/src/a.ts"), used("Edit", "/w/src/a.ts")], "/w/");
  expect(story).toEqual({ now: "Changing a.ts", said: "I see.", read: 1, changed: [{ file: "src/a.ts", times: 2 }] });
});
