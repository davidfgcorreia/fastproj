export type NodeKind = "page" | "component" | "endpoint" | "table" | "module";
export type LinkKind = "renders" | "http" | "reads" | "writes" | "imports";
export type Location = { file: string; line: number };
export type GraphNode = { id: string; kind: NodeKind; label: string; language: string; location: Location };
export type Hop = Location & { symbol: string };
export type GraphLink = { from: string; to: string; kind: LinkKind; certainty: "proven" | "guessed"; evidence: Hop[] };
export type Graph = { nodes: GraphNode[]; links: GraphLink[]; unresolved: (Location & { expression: string })[] };
export type Analysis = { repo: string; architecture: Graph; modules: Graph };
export type Excerpt = { start: number; lines: string[] };

async function get<T>(url: string): Promise<T> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(await response.text());
  return response.json() as Promise<T>;
}

export const fetchAnalysis = () => get<Analysis>("/api/analysis");
export const fetchExcerpt = ({ file, line }: Location) =>
  get<Excerpt>(`/api/source?${new URLSearchParams({ file, line: String(line) })}`);
