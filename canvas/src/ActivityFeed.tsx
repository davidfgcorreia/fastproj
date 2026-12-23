import type { Activity } from "./api";
import { relative } from "./paths";
import { Prose } from "./Prose";

function Entry({ item, workspace }: { item: Activity; workspace: string }) {
  const who = item.agent && <b className="who">{item.agent}</b>;
  switch (item.type) {
    case "said":
      return <li>{who} <Prose text={relative(item.text, workspace)} /></li>;
    case "used":
      return <li className="used">{who} <b>{item.tool}</b> {relative(item.target, workspace)}</li>;
    case "joined":
      return <li>{who} starts</li>;
    case "left":
      return null;
    case "failed":
      return <li><b className="failed">Stopped with an error</b> {item.message && relative(item.message, workspace)}</li>;
  }
}

export function ActivityFeed({ items, workspace }: { items: Activity[]; workspace: string }) {
  if (items.length === 0) return <p className="quiet">Nothing yet.</p>;
  return (
    <ol className="activity" reversed>
      {items.map((item, index) => <Entry key={index} item={item} workspace={workspace} />).reverse()}
    </ol>
  );
}
