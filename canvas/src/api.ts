export type NodeKind = "page" | "component" | "endpoint" | "table" | "module";
export type LinkKind = "renders" | "http" | "reads" | "writes" | "imports";
export type Location = { file: string; line: number };
export type GraphNode = { id: string; kind: NodeKind; label: string; language: string; location: Location; end: number; /** The row of the map it was put in by hand. */ flow?: string; /** Code elsewhere that belongs to the block, such as a base class of a table. */ parts?: (Location & { end: number })[] };
export type Hop = Location & { symbol: string };
export type GraphLink = { from: string; to: string; kind: LinkKind; certainty: "proven" | "guessed"; evidence: Hop[]; /** The function behind it, when many blocks go through that. */ shared?: string; /** It is not there until somebody opens a dialog. */ in_dialog?: true };
export type Graph = { nodes: GraphNode[]; links: GraphLink[]; unresolved: (Location & { expression: string })[] };
/** `mark` changes when the code does. */
export type GraphReply = { kind: "architecture" | "modules"; repo: string; mark: string; graph: Graph };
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

/** What changed since the user last looked at a run, at `since` in milliseconds since 1970. */
export type News = { since: number; nodes: Record<string, Change>; links: (Pick<GraphLink, "from" | "to" | "kind"> & { change: Change })[]; files: FileDiff[] };

export type State =
  | { name: "queued" }
  | { name: "working"; process: { pid: number; started: number } | null; from: number }
  | { name: "checking" }
  | { name: "ready" }
  | { name: "needs-you"; reason: string }
  | { name: "cancelled" };

export type DesignBlock = {
  kind: NodeKind; label: string; purpose: string; inputs: string; outputs: string; rules: string[]; acceptance: string[]; /** Have to be true for every input, and are proven. Missing in designs from before there were any. */ promises?: string[];
  /** The row of the map it belongs to, when that was chosen. */
  flow: string;
};
export type Design = {
  title: string;
  goal: string;
  blocks: DesignBlock[];
  links: { from: string; to: string; kind: LinkKind }[];
};

export type Mistake = Location & { was: string; now: string; is_noticed: boolean };
export type Prover = "crosshair" | "kani" | "dafny" | "rattle";
/** A sentence that has to be true for every input. */
export type Promised = { id: string; name: string; says: string; harm: string | null; prover: Prover; location: Location; end: number; about: { name: string; location: Location; end: number }[]; /** What the prover believes without a proof. */ trusts: string[] };
export type Proof = { verdict: "proven" | "broken" | "open" | "failed" | "no-prover"; detail: string; /** The input that breaks it. */ example: string | null; mistakes: Mistake[] };
export type Proven = { promise: Promised; proof: Proof; is_new: boolean; was_broken: boolean; limits: string };
export type Known = Promised & { proof: Proof | null; /** Whether the proof is about the code as it is now. */ is_current: boolean; limits: string };
export type PromiseIdea = { says: string; harm: string; file: string; function: string; needs_work: boolean };
export type PromisesReply = { doing: string | null; problem: string | null; promises: Known[]; provers: { prover: Prover; name: string; language: string; is_ready: boolean; megabytes: number | null }[]; ideas: PromiseIdea[]; ideas_usd: number; /** Functions that are worth a promise by their names. */ candidates: { name: string; location: Location; end: number }[] };
export type Digest = { is_unread: boolean; summary: string; bugs: number; risks: number; suggestions: number; worst: string | null; cover: number | null; has_before: boolean; /** Pages that could not be opened. */ unseen: string[]; /** They ask to sign in. */ is_locked: boolean };
export type CheckResult = { name: string; passed: boolean; failed_before: boolean; is_for_agent: boolean; output: string };

export type Run = {
  id: string;
  design: Design;
  options: { model: string | null; budget_usd: number; team: boolean; review: boolean };
  /** What the user told the agent after the design. */
  messages?: string[];
  state: State;
  is_over_limit: boolean;
  /** Its work is on the branch that the user is on. */
  is_merged?: boolean;
  /** What reading the change has cost. */
  review_usd: number;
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
  source: ({ type: "pull-request" } & OpenRequest) | { type: "local"; branch: string | null; /** The one commit it is about. */ commit?: string } | null;
  /** The feature it belongs to. Without a ticket it finishes the whole feature. */
  part?: { feature: string; ticket: number | null } | null;
  /** When several agents try the same. */
  attempt?: Attempt | null;
  /** From the lowest to the highest. `before` is missing when the command did not work on the old code. */
  measured?: { before: number[] | null; after: number[] } | null;
  /** Made on purpose, to see whether new tests notice them. */
  mistakes?: Mistake[] | null;
  /** What the run promises about the code, and what it could have broken. */
  proven?: Proven[] | null;
  /** What its results say, in short. `cover` is the place in the report of the page that shows the change best. */
  digest?: Digest | null;
  progress: Step[];
  checks: CheckResult[];
};

export type Measure = { command: string; is_lower_better: boolean; target: number | null };
export type Attempt = { group: string; number: number; way: string; measure: Measure | null; is_dropped: boolean; /** The numbers of the attempts it goes on from. */ builds_on?: number[]; /** When a number is improved round after round. */ rounds?: { most: number; ended: string | null } | null };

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
export type Speed = {
  /** Bytes of scripts and styles. Zero when that was not measured. */
  code?: number; shown: number; range: [number, number]; requests: Record<string, number> };
export type Loaded =
  | ({ result: "shown" } & Speed)
  | { result: "failed"; problem: string }
  | { result: "absent" }
  | { result: "unknown" };
/** Whether the page looks as before. `unsteady` pages look different each time they are opened. */
export type Look = "same" | "different" | "unsteady" | "unknown";
export type PageSpeed = { path: string; before: Loaded; after: Loaded; look?: Look; filled_look?: Look; is_cut?: boolean; phone_look?: Look; obstacles?: Obstacle[] };
/** Something that makes a page hard to use for somebody. */
export type Obstacle = { kind: "contrast" | "name" | "label" | "picture" | "cut"; /** The text, or where it is. */ what: string; detail: string; is_only_on_phone: boolean; /** The change is not to blame for it. */ was_there: boolean };
export type Report = {
  pages: PageSpeed[];
  note: string | null;
  code: { files: number; added: number; removed: number; added_in_tests: number };
  /** What the blocks that changed look like, by block id. Older reports have none. */
  before?: Record<string, Picture>;
  after?: Record<string, Picture>;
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

/** What is asked again and again. The same answer gives the same object, so that nothing is drawn again. */
const answers = new Map<string, { text: string; value: unknown }>();
async function again<T>(url: string): Promise<T> {
  const text = await (await send(url)).text();
  const known = answers.get(url);
  if (known?.text === text) return known.value as T;
  const value = JSON.parse(text) as T;
  answers.set(url, { text, value });
  return value;
}

/** What the server remembers. With `after`, the code as it is now, or nothing when that is the same. */
export async function fetchGraph(kind: GraphReply["kind"], after?: string): Promise<GraphReply | undefined> {
  const response = await send(`/api/${kind}${after === undefined ? "" : `?${new URLSearchParams({ after })}`}`);
  return response.status === 204 ? undefined : { ...(await response.json() as Omit<GraphReply, "kind">), kind };
}
export const fetchExcerpt = ({ file, line }: Location) =>
  request<Excerpt>(`/api/source?${new URLSearchParams({ file, line: String(line) })}`);
export const fetchReach = (block: string) => request<Reached[]>(`/api/reach?${new URLSearchParams({ block })}`);
export const fetchRuns = () => again<Run[]>("/api/runs");
export const fetchReview = (id: string) => request<Review>(`/api/runs/${id}/review`);
export const lookAt = (id: string) => post<News | null>(`/api/runs/${id}/seen`);
export const fetchResults = (id: string) => request<Results>(`/api/runs/${id}/report`);
export const fetchPicture = async (id: string, step: number) => (await send(`/api/runs/${id}/demo/${step}`)).blob();
export const fetchPagePicture = async (id: string, page: number, version: `${"" | "filled-" | "phone-"}${"before" | "after"}`) =>
  (await send(`/api/runs/${id}/pages/${page}/${version}`)).blob();
export const fetchLook = async (id: string, side: "before" | "after", file: string) => (await send(`/api/runs/${id}/looks/${side}/${file}`)).blob();
export const fetchActivity = (id: string, after: number) =>
  request<ActivityPage>(`/api/runs/${id}/activity?after=${after}`);
export const startPreview = (id: string) => post<{ url: string; entry: string | null }>(`/api/runs/${id}/preview`);
export const cancelRun = (id: string) => post<Run>(`/api/runs/${id}/cancel`);
export const resumeRun = (id: string, message: string, picture?: string) => post<Run>(`/api/runs/${id}/resume`, { message, picture });
/** What the user chose in a live page. The first component is the one that drew it. */
export type PointedAt = { path: string; markup: string; text: string; components: string[] };
/** A live page as it is now, without scripts. */
export type PageCopy = { html: string; width: number; height: number };
/** A JPEG in base64, with a frame around what was chosen. */
export const drawPage = (run: string | undefined, page: PageCopy) => post<string>("/api/preview/picture", { run: run ?? null, page });
export const fetchPlan = (id: string) => request<Plan>(`/api/runs/${id}/pull-request`);
export const publish = (id: string, order: Order) => post<PullRequest>(`/api/runs/${id}/pull-request`, order);

export type Choice = { label: string; description: string };
export type Question = { text: string; options: Choice[]; takes_several: boolean };
export type Message = { is_user: boolean; text: string; about: string | null; questions: Question[] };
export type Mockup = { name: "drawing" } | { name: "ready"; file: number } | { name: "failed"; problem: string };
export type Ticket = {
  number: number; title: string; description: string; blocks: string[]; files: string[]; done_when: string[]; waits_for: number[];
  model: string | null; budget_usd: number; run: string | null; is_paused?: boolean;
};
export type TicketStatus = "to-do" | "working" | "review" | "needs-you" | "paused" | "done";
export type Feature = {
  id: string;
  created_at: number;
  design: Design;
  chat: Message[];
  mockups: Record<string, Mockup>;
  tickets: Ticket[];
  agreements: { name: string; format: string; tickets: number[] }[];
  stage: { name: "designing" } | { name: "planned" } | { name: "building"; branch: string; whole: string | null; paused: boolean };
  problem: string | null;
  cost_usd: number;
  busy: "thinking" | "splitting" | null;
  progress: { number: number; status: TicketStatus; reason: string | null; cost_usd: number; is_question: boolean; is_over_limit: boolean }[];
  spent_usd: number;
};
const change = <T>(method: string, url: string, body?: object) =>
  request<T>(url, { method, headers: { "content-type": "application/json" }, body: JSON.stringify(body ?? {}) });
const feature = (id: string) => `/api/features/${id}`;
export const fetchFeatures = () => again<Feature[]>("/api/features");
export const fetchFeature = (id: string) => request<Feature>(feature(id));
export const createFeature = () => post<Feature>("/api/features");
export const saveDesign = (id: string, design: Design) => change<Feature>("PUT", feature(id), design);
export const deleteFeature = (id: string) => change<null>("DELETE", feature(id));
export const say = (id: string, text: string, about: string | null) => post<Feature>(`${feature(id)}/chat`, { text, about });
export const acceptTicket = (id: string, ticket: number) => post<Feature>(`${feature(id)}/tickets/${ticket}/accept`);
export const raiseLimit = (run: string, budget_usd: number) => post<Run>(`/api/runs/${run}/limit`, { budget_usd });
export const stopThinking = (id: string) => post<Feature>(`${feature(id)}/stop`);
export const retryChat = (id: string) => post<Feature>(`${feature(id)}/retry`);
export const drawMockup = (id: string, block: string, wish: string) =>
  send(`${feature(id)}/mockups`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ block, wish }) });
export const fetchMockup = async (id: string, file: number) => (await send(`${feature(id)}/mockups/${file}`)).text();
export const createTickets = (id: string) => post<Feature>(`${feature(id)}/tickets`);
export const writeTicket = (id: string, ticket: Ticket) => change<Feature>("PUT", `${feature(id)}/tickets`, ticket);
export const unplanFeature = (id: string) => change<Feature>("DELETE", `${feature(id)}/tickets`);
export const buildFeature = (id: string) => post<Feature>(`${feature(id)}/build`);
export const pauseFeature = (id: string, ticket: number | null) => post<Feature>(`${feature(id)}/pause`, { ticket });
export const resumeFeature = (id: string, ticket: number | null) => post<Feature>(`${feature(id)}/resume`, { ticket });
export const tellTicket = (id: string, ticket: number, text: string) => post<Feature>(`${feature(id)}/tickets/${ticket}/message`, { text });

export type Trial = { path: string; picture: string };
export type FileHealth = { file: string; lines: number; changes: number; fixes: number; is_busy: boolean; is_untested: boolean; is_unused: boolean };
export type Use = { from: string; to: string; location: Location };
export type Circle = { folders: string[]; closing: Use[] };
export type Health = { files: FileHealth[]; circles: Circle[] };
export const fetchHealth = () => request<Health>("/api/health");
export type Tour = { about: string; stops: { title: string; text: string; blocks: string[] }[]; /** How many commits came after it. */ behind: number };
export type Inquiry = { question: string; answer: string; blocks: string[]; places: { title: string; file: string; line: number }[]; cost_usd: number };
export type Inquiries = { /** The question that Claude looks into now. */ asking: string | null; problem: string | null; /** The last one comes first. */ answered: Inquiry[] };
export const fetchInquiries = () => again<Inquiries>("/api/ask");
export const inquire = (question: string) => send("/api/ask", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ question }) });
export const stopInquiry = () => send("/api/ask/stop", { method: "POST" });
export type TourReply = { is_running: boolean; problem: string | null; tour: Tour | null };
export const fetchTour = () => again<TourReply>("/api/tour");
export const makeTour = () => send("/api/tour", { method: "POST" });

/** One commit, measured on its own. */
export type SpeedPoint = { pages: Record<string, Loaded>; problem: string | null };
export type Compared = { from: string; to: string; pages: PageSpeed[]; problem: string | null };
export type Commit = { id: string; subject: string; at: number };
/** The oldest commit is first. `doing` says what the search does while there is one. */
export type SpeedHistory = { can_run: boolean; doing: string | null; problem: string | null; pages: string[]; commits: Commit[]; points: Record<string, SpeedPoint>; compared: Compared[]; /** Pages of the user's own code, measured when a task was checked. */ seen: Record<string, { speed: Speed; at: number; title: string }> };
export const fetchSpeed = () => again<SpeedHistory>("/api/speed");
export const measureSpeed = (pages: string[], commits: number) => send("/api/speed", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ pages, commits }) });
export const stopSpeed = () => send("/api/speed/stop", { method: "POST" });

export type Task = { title: string; goal: string; blocks?: Design["blocks"]; options: { model: string | null; budget_usd: number; /** Files that the agent only writes tests for. */ tests_for?: string[]; /** Sentences that the agent has to prove. */ promises?: string[] }; /** What the user pointed at. */ picture?: string };
export const startTask = (task: Task) => post<Run>("/api/runs", task);
export const fetchPromises = () => again<PromisesReply>("/api/promises");
/** Without any ids, all that have no answer about the code of today. */
export const provePromises = (ids: string[]) => send("/api/promises/prove", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ ids }) });
export const stopPromises = () => send("/api/promises/stop", { method: "POST" });
export const getProver = (prover: Prover) => send(`/api/promises/provers/${prover}`, { method: "POST" });
export const findPromises = () => send("/api/promises/ideas", { method: "POST" });
export const declinePromise = (says: string) => send("/api/promises/ideas/decline", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ says }) });
export type Way = { text: string; model: string | null };
export const startAttempts = (task: Task, ways: Way[], measure: Measure | null) => post<Run[]>("/api/attempts", { task, ways, measure });
export const optimise = (task: Task, measure: Measure, rounds: number) => post<Run>("/api/optimise", { task, measure, rounds });
/** A new attempt with everything of `keep`, and `what` from `take`. */
export const combineAttempts = (keep: string, take: string, what: string) => post<Run>("/api/attempts/combine", { keep, take, what });
export const findWays = (goal: string, measure: string | null, count: number) => post<{ ways: string[]; cost_usd: number }>("/api/attempts/ways", { goal, measure, count });
export const keepAttempt = (id: string) => post<Run>(`/api/runs/${id}/keep`);
export type Rule = { name: string; from?: string; never?: string; except?: string[] };
export type RulesReply = { rules: Rule[]; breaks: { rule: string; from: string; to: string; location: Location }[]; suggestions: { rule: Rule; why: string }[]; /** Rules that the user seems to have, from what they told agents. */ lessons: { rule: Rule; said: { subject: string; task: string; text: string }[] }[]; remarks: number; tasks: number; read: number };
export const learnRules = () => post<RulesReply>("/api/rules/learn");
export const declineRule = (name: string) => post<RulesReply>("/api/rules/decline", { name });
/** What was wrong and was stopped before the user had to find it. */
export type Stop = { run: string; title: string; at: number; by: { kind: "check" | "review"; name: string }; times: number; said: string };
export type NetPart = { dir: string; files: number; checks: { name: string; is_after_every_edit: boolean }[] };
export type Net = { parts: NetPart[]; stops: Stop[]; tasks: number };
export const fetchNet = () => request<Net>("/api/net");
export const fetchRules = () => request<RulesReply>("/api/rules");
export const saveRules = (rules: Rule[]) => post<RulesReply>("/api/rules", { rules });
export type SetupFacts = { toml: string; /** Why the file cannot be read. */ problem: string | null; services: string[]; containers: string[]; browser_tests: string[]; /** How it gets past a page that asks to sign in. `demo` is as the latest demo did. */ way_in: "file" | "demo" | "unknown"; is_committed: boolean };
export const fetchSetup = () => request<SetupFacts>("/api/setup");
export const saveSetup = (toml: string) => post<null>("/api/setup", { toml });
export const draftSetup = (toml: string, problem: string) => post<{ toml: string; notes: string[]; cost_usd: number }>("/api/setup/draft", { toml, problem });
export const trySetup = (toml: string) => post<Trial>("/api/setup/trial", { toml });
export type OpenRequest = { number: number; title: string; url: string; isDraft: boolean; author: { login: string } };
export const fetchPullRequests = () => request<OpenRequest[]>("/api/pull-requests");
export const takeIn = (number: number) => post<Run>(`/api/pull-requests/${number}`, {});
export type Work = { uncommitted: number; branches: { name: string; commits: number; subject: string }[]; commits: { id: string; subject: string; author: string; at: number }[] };
export const fetchWork = () => request<Work>("/api/work");
export const takeInWork = (branch: string | null) => post<Run>("/api/work", { branch });
export const takeInCommit = (commit: string) => post<Run>("/api/work", { branch: null, commit });
export type MergePlan = { into: string; outcome: { name: "empty" | "merged" | "clean" } | { name: "conflicts"; files: string[] }; undecided: string[] };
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
/** The limit to offer when what was allowed is spent. */
export const nextLimit = (spent: number) => Math.ceil(spent) + 10;
