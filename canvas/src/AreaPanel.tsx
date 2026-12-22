import type { Finding, Reached } from "./api";
import { CHANGE_WORDS } from "./change";
import { SEVERITY } from "./FindingList";
import { findingsIn } from "./marks";
import { Prose } from "./Prose";
import { ReachList } from "./Reach";
import { type Area, linkId } from "./selection";
import { hasChanged, type ShownGraph } from "./simplify";

const name = (id: string) => id.slice(id.indexOf(":") + 1);
const VERB = { renders: "shows", http: "requests", reads: "reads from", writes: "writes to", imports: "uses" };

/** How one part of the app was affected. */
export function AreaPanel({ area, graph, findings, reached, onBlock, onLink, onOpenFile }: {
  area: Area; graph: ShownGraph; findings: Finding[]; reached: Reached[];
  onBlock: (id: string) => void; onLink: (id: string) => void; onOpenFile: (file: string) => void;
}) {
  const own = new Set(area.blocks);
  const nodes = graph.nodes.filter((node) => own.has(node.id));
  const changed = nodes.filter(hasChanged);
  const links = graph.links.filter((link) => hasChanged(link) && (own.has(link.from) || own.has(link.to)));
  const found = [...new Set(nodes.flatMap((node) => findingsIn(node, findings)))];
  const noticing = reached.filter(({ page }) => own.has(page));
  const isUntouched = changed.length + links.length + found.length + noticing.length === 0;
  return (
    <>
      <p className="kind">{area.place}</p>
      <h2>{area.name}</h2>
      {isUntouched && <p>Nothing changed in here, and no page in here can notice the change.</p>}
      {changed.length > 0 && <>
        <h3>What changed here</h3>
        <ul>{changed.map((node) => (
          <li key={node.id}><button data-change={node.change} onClick={() => onBlock(node.id)}>{node.label}<small className="mark">{node.change && CHANGE_WORDS[node.change]}</small></button></li>
        ))}</ul>
      </>}
      {found.length > 0 && <>
        <h3>Problems found here</h3>
        <ul>{found.map((finding) => (
          <li key={`${finding.file}:${finding.line} ${finding.title}`}><button onClick={() => onOpenFile(finding.file)}><b className="failed">{SEVERITY[finding.severity]}</b> <Prose text={finding.title} /><small className="quiet">{finding.file}:{finding.line}</small></button></li>
        ))}</ul>
      </>}
      {links.length > 0 && <>
        <h3>Connections that changed</h3>
        <ul>{links.map((link) => (
          <li key={linkId(link)}><button data-change={link.change} onClick={() => onLink(linkId(link))}>{name(link.from)} <em>{VERB[link.kind]}</em> {name(link.to)}<small className="mark">{link.change && CHANGE_WORDS[link.change]}</small></button></li>
        ))}</ul>
      </>}
      {noticing.length > 0 && <>
        <h3>Not changed, but can notice it</h3>
        <ReachList reached={noticing} onOpen={onBlock} />
      </>}
    </>
  );
}
