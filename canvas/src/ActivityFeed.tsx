import type { Activity } from "./api";
import { relative } from "./paths";

function Entry({ item, workspace }: { item: Activity; workspace: string }) {
  switch (item.type) {
    case "said":
      return <li>{relative(item.text, workspace)}</li>;
    case "used":
      return <li className="used"><b>{item.tool}</b> {relative(item.target, workspace)}</li>;
    case "finished":
      return (
        <li><b>{item.succeeded ? "Finished" : "Stopped with an error"}</b> {relative(item.message, workspace)}</li>
      );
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
