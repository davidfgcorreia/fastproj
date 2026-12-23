import { Icon, type IconName } from "./Icons";
import { forgetDraft } from "./attempts";
import { go, type Route } from "./route";

type Page = { name: string; icon: IconName; to: Route; types: Route["type"][] };
/** What it is for: finding out, working on it, and settings. */
const PAGES: Page[][] = [
  [{ name: "Home", icon: "home", to: { type: "home" }, types: ["home"] }],
  [
    { name: "Architecture", icon: "map", to: { type: "repo", view: "architecture" }, types: ["design"] },
    { name: "Files", icon: "folder", to: { type: "repo", view: "modules" }, types: [] },
  ],
  [
    { name: "Review", icon: "review", to: { type: "pulls" }, types: ["pulls", "run"] },
    { name: "Attempts", icon: "attempts", to: { type: "attempts", id: undefined }, types: ["attempts"] },
  ],
  [
    { name: "Speed", icon: "speed", to: { type: "speed" }, types: ["speed"] },
    { name: "Promises", icon: "proven", to: { type: "promises" }, types: ["promises"] },
    { name: "Rules", icon: "rules", to: { type: "rules" }, types: ["rules"] },
    { name: "Setup", icon: "setup", to: { type: "setup" }, types: ["setup"] },
  ],
];

const isMac = /Mac/.test(navigator.platform);

export function Sidebar({ repo, route, onSearch }: { repo: string; route: Route; onSearch: () => void }) {
  const isHere = ({ to, types }: Page) => types.includes(route.type) || (route.type === "repo" && to.type === "repo" && route.view === to.view);
  return (
    <nav className="sidebar" aria-label="Pages">
      <div className="repo" title={repo}>
        <svg viewBox="0 0 22 22" aria-hidden="true">
          <rect width="13" height="10" rx="2.5" fill="var(--component)" /><rect x="15" width="7" height="10" rx="2.5" fill="var(--endpoint)" />
          <rect y="12" width="7" height="10" rx="2.5" fill="var(--page)" /><rect x="9" y="12" width="13" height="10" rx="2.5" fill="var(--table)" />
        </svg>
        <strong>{repo}</strong>
      </div>
      <button className="search" title="Search everything" onClick={onSearch}><Icon name="search" /><span>Search</span><kbd>{isMac ? "⌘" : "Ctrl"} K</kbd></button>
      {PAGES.map((pages) => <div key={pages[0]?.name} className="pages">{pages.map((page) => (
        <button key={page.name} title={page.name} aria-current={isHere(page) ? "page" : undefined} onClick={() => { forgetDraft(); go(page.to); }}><Icon name={page.icon} /><span>{page.name}</span></button>
      ))}</div>)}
    </nav>
  );
}
