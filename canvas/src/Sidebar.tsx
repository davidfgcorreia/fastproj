import { Icon, type IconName } from "./Icons";
import { forgetDraft } from "./attempts";
import { go, type Route } from "./route";

const PAGES: { name: string; icon: IconName; to: Route; types: Route["type"][] }[] = [
  { name: "Architecture", icon: "map", to: { type: "repo", view: "architecture" }, types: ["design"] },
  { name: "Files", icon: "folder", to: { type: "repo", view: "modules" }, types: [] },
  { name: "Review", icon: "review", to: { type: "pulls" }, types: ["pulls", "run"] },
  { name: "Attempts", icon: "attempts", to: { type: "attempts", id: undefined }, types: ["attempts"] },
  { name: "Rules", icon: "rules", to: { type: "rules" }, types: ["rules"] },
  { name: "Setup", icon: "setup", to: { type: "setup" }, types: ["setup"] },
];

export function Sidebar({ repo, route }: { repo: string; route: Route }) {
  const isHere = ({ to, types }: (typeof PAGES)[number]) => (
    types.includes(route.type) || (route.type === "repo" && to.type === "repo" && route.view === to.view)
  );
  return (
    <nav className="sidebar" aria-label="Pages">
      <div className="repo" title={repo}>
        <svg viewBox="0 0 22 22" aria-hidden="true">
          <rect width="13" height="10" rx="2.5" fill="oklch(0.77 0.1 205)" /><rect x="15" width="7" height="10" rx="2.5" fill="oklch(0.74 0.14 303)" />
          <rect y="12" width="7" height="10" rx="2.5" fill="oklch(0.76 0.13 256)" /><rect x="9" y="12" width="13" height="10" rx="2.5" fill="oklch(0.74 0.15 348)" />
        </svg>
        <strong>{repo}</strong>
      </div>
      {PAGES.map((page) => (
        <button key={page.name} title={page.name} aria-current={isHere(page) ? "page" : undefined} onClick={() => { forgetDraft(); go(page.to); }}><Icon name={page.icon} /><span>{page.name}</span></button>
      ))}
    </nav>
  );
}
