export type NodeKind = "page" | "component" | "endpoint" | "table" | "module";
export type LinkKind = "renders" | "http" | "reads" | "writes" | "imports";
export type Location = { file: string; line: number };
export type GraphNode = { id: string; kind: NodeKind; label: string; language: string; location: Location; end: number };
export type Hop = Location & { symbol: string };
export type GraphLink = { from: string; to: string; kind: LinkKind; certainty: "proven" | "guessed"; evidence: Hop[] };
export type Graph = { nodes: GraphNode[]; links: GraphLink[]; unresolved: (Location & { expression: string })[] };
export type Analysis = { repo: string; architecture: Graph; modules: Graph };
export type Excerpt = { start: number; lines: string[] };

export type Change = "added" | "changed" | "removed" | "same";
export type FileDiff = { file: string; patch: string };
export type Review = {
  nodes: (GraphNode & { change: Change })[];
  links: (GraphLink & { change: Change })[];
  files: FileDiff[];
};

export type State =
  | { name: "queued" }
  | { name: "working"; process: { pid: number; started: number } | null; from: number }
  | { name: "checking" }
  | { name: "ready" }
  | { name: "needs-you"; reason: string }
  | { name: "cancelled" };

export type Design = {
  title: string;
  goal: string;
  blocks: {
    kind: NodeKind; label: string; purpose: string; inputs: string; outputs: string; rules: string[]; acceptance: string[];
  }[];
  links: { from: string; to: string; kind: LinkKind }[];
};

export type CheckResult = { name: string; passed: boolean; failed_before: boolean; is_for_agent: boolean; output: string };

export type Run = {
  id: string;
  design: Design;
  options: { model: string | null; budget_usd: number };
  state: State;
  created_at: number;
  workspace: string;
  branch: string;
  base: string;
  session: string;
  cost_usd: number;
  turns: number;
  checks: CheckResult[];
};

export type Activity =
  | { type: "said"; text: string }
  | { type: "used"; tool: string; target: string }
  | { type: "finished"; succeeded: boolean; message: string };
export type ActivityPage = { items: Activity[]; next: number };

/** The server prints an address with a key, so that only this browser can use it. */
function readKey(): string {
  const hash = new URLSearchParams(window.location.hash.slice(1));
  const key = hash.get("key");
  if (key) {
    localStorage.setItem("key", key);
    hash.delete("key");
    history.replaceState(null, "", `#${hash}`);
  }
  return localStorage.getItem("key") ?? "";
}
const key = readKey();

async function request<T>(url: string, init: RequestInit = {}): Promise<T> {
  const response = await fetch(url, { ...init, headers: { ...init.headers, "x-fastproj-key": key } });
  if (!response.ok) throw new Error(await response.text());
  return response.json() as Promise<T>;
}

const post = <T>(url: string, body?: object) =>
  request<T>(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body ?? {}) });

export const fetchAnalysis = () => request<Analysis>("/api/analysis");
export const fetchExcerpt = ({ file, line }: Location) =>
  request<Excerpt>(`/api/source?${new URLSearchParams({ file, line: String(line) })}`);
export const fetchRuns = () => request<Run[]>("/api/runs");
export const startRun = (design: Design, options: Run["options"]) => post<Run>("/api/runs", { design, ...options });
export const fetchReview = (id: string) => request<Review>(`/api/runs/${id}/review`);
export const fetchActivity = (id: string, after: number) =>
  request<ActivityPage>(`/api/runs/${id}/activity?after=${after}`);
export const startPreview = (id: string) => post<{ url: string }>(`/api/runs/${id}/preview`);
export const cancelRun = (id: string) => post<Run>(`/api/runs/${id}/cancel`);
export const resumeRun = (id: string, message: string) => post<Run>(`/api/runs/${id}/resume`, { message });
export const checkRun = (id: string) => post<Run>(`/api/runs/${id}/check`);
