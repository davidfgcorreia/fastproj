export type NodeKind = "page" | "component" | "endpoint" | "table" | "module";
export type LinkKind = "renders" | "http" | "reads" | "writes" | "imports";
export type Location = { file: string; line: number };
export type GraphNode = { id: string; kind: NodeKind; label: string; language: string; location: Location; end: number; /** Code elsewhere that belongs to the block, such as a base class of a table. */ parts?: (Location & { end: number })[] };
export type Hop = Location & { symbol: string };
export type GraphLink = { from: string; to: string; kind: LinkKind; certainty: "proven" | "guessed"; evidence: Hop[]; /** The function behind it, when many blocks go through that. */ shared?: string };
export type Graph = { nodes: GraphNode[]; links: GraphLink[]; unresolved: (Location & { expression: string })[] };
export type Analysis = { repo: string; architecture: Graph; modules: Graph };
export type Excerpt = { start: number; lines: string[] };

/** `to-add` and `to-change` are what a design wants while agents still work on it. */
export type Change = "added" | "changed" | "removed" | "same" | "to-add" | "to-change";
export type FileDiff = { file: string; patch: string };
export type Review = {
  nodes: (GraphNode & { change: Change })[];
  links: (GraphLink & { change: Change })[];
  files: FileDiff[];
  reached: Reached[];
};
/** A page that can notice a change. It uses the block, or shows data that the block writes. */
export type Reached = { page: string; why: "uses" | "data"; through: string[] };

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
  options: { model: string | null; budget_usd: number; team: boolean; review: boolean };
  /** What the user told the agent after the design. */
  messages?: string[];
  state: State;
  created_at: number;
  workspace: string;
  branch: string;
  base: string;
  session: string;
  effort: {
    /** The last turn was cut short, so its cost and time are not known. */
    is_partial: boolean;
    cost_usd: number; turns: number; model_seconds: number; sent_back: number; models: string[];
    input_tokens: number; cached_tokens: number; output_tokens: number;
  };
  /** Where finished code came from. Null when an agent builds a design. */
  source: ({ type: "pull-request" } & OpenRequest) | { type: "local"; branch: string | null } | null;
  progress: Step[];
  checks: CheckResult[];
};

/** One step of the checks that run right now. `started` is in milliseconds since 1970. */
export type Step = { name: string; started: number; done: { seconds: number; passed: boolean } | null };

export type DemoStep = { why?: string } & (
  | { do: "visit"; path: string }
  | { do: "fill"; field: string; value: string }
  | { do: "click"; text: string }
  | { do: "see"; text: string }
);
export type Recording = {
  steps: (DemoStep & { is_start: boolean; at: [number, number] | null; problem: string | null })[];
  errors: string[];
};
export type Speed = { shown: number; range: [number, number]; requests: Record<string, number> };
export type Loaded =
  | ({ result: "shown" } & Speed)
  | { result: "failed"; problem: string }
  | { result: "absent" }
  | { result: "unknown" };
/** Whether the page looks as before. `unsteady` pages look different each time they are opened. */
export type Look = "same" | "different" | "unsteady" | "unknown";
export type PageSpeed = { path: string; before: Loaded; after: Loaded; look?: Look; filled_look?: Look; is_cut?: boolean };
export type Report = {
  pages: PageSpeed[];
  note: string | null;
  code: { files: number; added: number; removed: number; added_in_tests: number };
};
export type Finding = {
  file: string; line: number; severity: "bug" | "risk" | "suggestion"; title: string; why: string; fix: string;
  status: "open" | "dismissed" | "sent";
};
/** `problem` says why there is no review. */
export type Findings = { summary: string; items: Finding[]; cost_usd: number; problem: string | null };
export type Results = { report: Report | null; recording: Recording | null; findings: Findings | null; pull_request: PullRequest | null };
export type PullRequest = { url: string };
export type Plan = {
  repo: string; is_private: boolean; into: string; branch: string; title: string; body: string;
  comments: number; unpublished: string[];
};
export type Order = { title: string; body: string; is_draft: boolean; with_findings: boolean };

/** `agent` is the member of a team. It is null for the lead, or for an agent that works alone. */
export type Activity = { agent: string | null } & (
  | { type: "said"; text: string }
  | { type: "used"; tool: string; target: string }
  | { type: "joined"; task: string }
  | { type: "left"; task: string; succeeded: boolean }
  | { type: "failed"; message: string }
);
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

async function send(url: string, init: RequestInit = {}): Promise<Response> {
  const response = await fetch(url, { ...init, headers: { ...init.headers, "x-fastproj-key": key } });
  if (!response.ok) throw new Error(await response.text());
  return response;
}

const request = async <T>(url: string, init?: RequestInit) => (await send(url, init)).json() as Promise<T>;

const post = <T>(url: string, body?: object) =>
  request<T>(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body ?? {}) });

export const fetchAnalysis = () => request<Analysis>("/api/analysis");
export const fetchExcerpt = ({ file, line }: Location) =>
  request<Excerpt>(`/api/source?${new URLSearchParams({ file, line: String(line) })}`);
export const fetchReach = (block: string) => request<Reached[]>(`/api/reach?${new URLSearchParams({ block })}`);
export const fetchRuns = () => request<Run[]>("/api/runs");
export const startRun = (design: Design, options: Run["options"]) => post<Run>("/api/runs", { design, ...options });
export const fetchReview = (id: string) => request<Review>(`/api/runs/${id}/review`);
export const fetchResults = (id: string) => request<Results>(`/api/runs/${id}/report`);
export const fetchPicture = async (id: string, step: number) => (await send(`/api/runs/${id}/demo/${step}`)).blob();
export const fetchPagePicture = async (id: string, page: number, version: `${"" | "filled-"}${"before" | "after"}`) =>
  (await send(`/api/runs/${id}/pages/${page}/${version}`)).blob();
export const fetchActivity = (id: string, after: number) =>
  request<ActivityPage>(`/api/runs/${id}/activity?after=${after}`);
export const startPreview = (id: string) => post<{ url: string; entry: string | null }>(`/api/runs/${id}/preview`);
export const cancelRun = (id: string) => post<Run>(`/api/runs/${id}/cancel`);
export const resumeRun = (id: string, message: string) => post<Run>(`/api/runs/${id}/resume`, { message });
export const fetchPlan = (id: string) => request<Plan>(`/api/runs/${id}/pull-request`);
export const publish = (id: string, order: Order) => post<PullRequest>(`/api/runs/${id}/pull-request`, order);
export type Drawing = { design: Design; questions: string[]; cost_usd: number };
export const draw = (request: string, current: Design | null, model: string | null) =>
  post<Drawing>("/api/drawing", { request, current, model });
export type Trial = { path: string; picture: string };
export const fetchSetup = () => request<{ toml: string }>("/api/setup");
export const saveSetup = (toml: string) => post<null>("/api/setup", { toml });
export const draftSetup = (toml: string, problem: string) => post<{ toml: string; notes: string[]; cost_usd: number }>("/api/setup/draft", { toml, problem });
export const trySetup = (toml: string) => post<Trial>("/api/setup/trial", { toml });
export type OpenRequest = { number: number; title: string; url: string; isDraft: boolean; author: { login: string } };
export const fetchPullRequests = () => request<OpenRequest[]>("/api/pull-requests");
export const takeIn = (number: number) => post<Run>(`/api/pull-requests/${number}`, {});
export type Work = { uncommitted: number; branches: { name: string; commits: number; subject: string }[] };
export const fetchWork = () => request<Work>("/api/work");
export const takeInWork = (branch: string | null) => post<Run>("/api/work", { branch });
export type MergePlan = { into: string; outcome: { name: "merged" | "clean" } | { name: "conflicts"; files: string[] }; undecided: string[] };
export const fetchMergePlan = (id: string) => request<MergePlan>(`/api/runs/${id}/merge`);
export const mergeRun = (id: string) => post<MergePlan>(`/api/runs/${id}/merge`);
export const resolveRun = (id: string) => post<Run>(`/api/runs/${id}/resolve`);
export const deleteRun = (id: string) => post<null>(`/api/runs/${id}/delete`);
export const commentOnSource = (id: string) => post<null>(`/api/runs/${id}/comment`);
export const fixFindings = (id: string, findings: number[], note: string) => post<Run>(`/api/runs/${id}/fix`, { findings, note });
export const markFinding = (id: string, index: number, status: Finding["status"]) =>
  post<Results>(`/api/runs/${id}/findings/${index}`, { status });
export const checkRun = (id: string) => post<Run>(`/api/runs/${id}/check`);

export type Picture = { file: string; width: number; height: number; /** Where in the app it was taken. */ page: string };
export type Gallery = { is_running: boolean; problem: string | null; can_run: boolean; pictures: Record<string, Picture> | null };
export const fetchGallery = () => request<Gallery>("/api/gallery");
export const makeGallery = () => send("/api/gallery", { method: "POST" });
export const fetchComponentPicture = async (file: string) => (await send(`/api/gallery/${file}`)).blob();
export const startRepoPreview = () => post<{ url: string; entry: string | null }>("/api/preview");
