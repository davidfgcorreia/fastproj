import { Icon, type IconName } from "./Icons";
import { go, type Route } from "./route";

const PAGES: { name: string; icon: IconName; to: Route; types: Route["type"][] }[] = [
  { name: "Architecture", icon: "map", to: { type: "repo", view: "architecture" }, types: ["design"] },
  { name: "Files", icon: "folder", to: { type: "repo", view: "modules" }, types: [] },
  { name: "Review", icon: "review", to: { type: "pulls" }, types: ["pulls", "run"] },
  { name: "Setup", icon: "setup", to: { type: "setup" }, types: ["setup"] },
];

export function Sidebar({ repo, route }: { repo: string; route: Route }) {
  const isHere = ({ to, types }: (typeof PAGES)[number]) => (
    types.includes(route.type) || (route.type === "repo" && to.type === "repo" && route.view === to.view)
  );
  return (
    <nav className="sidebar" aria-label="Pages">
      <strong title={repo}>{repo}</strong>
      {PAGES.map((page) => (
        <button key={page.name} title={page.name} aria-current={isHere(page) ? "page" : undefined} onClick={() => go(page.to)}><Icon name={page.icon} /><span>{page.name}</span></button>
      ))}
    </nav>
  );
}
