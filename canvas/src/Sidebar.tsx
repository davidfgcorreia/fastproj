import { Icon, type IconName } from "./Icons";
import { forgetDraft } from "./attempts";
import { go, type Route } from "./route";

type Page = { name: string; icon: IconName; to: Route; /** What it is for, for who points at it. */ about: string; isHere: (route: Route) => boolean };
const on = (...types: Route["type"][]) => ({ type }: Route) => types.includes(type);
const inFiles = (isHealth: boolean) => (route: Route) => route.type === "repo" && route.view === "modules" && (route.showsHealth ?? false) === isHealth;
/** In the order in which work goes: find out, make, check. */
const PAGES: { name?: string; pages: Page[] }[] = [
  { pages: [{ name: "Home", icon: "home", to: { type: "home" }, about: "Start something, and see what waits for you", isHere: on("home") }] },
  { name: "Understand", pages: [
    { name: "Architecture", icon: "map", to: { type: "repo", view: "architecture" }, about: "Your app as a map, from its pages to its data", isHere: (route) => route.type === "repo" && route.view === "architecture" },
    { name: "Files", icon: "folder", to: { type: "repo", view: "modules" }, about: "Your folders, and which use which", isHere: inFiles(false) },
    { name: "Code health", icon: "health", to: { type: "repo", view: "modules", showsHealth: true }, about: "Where a mistake is most likely, and what to do about it", isHere: inFiles(true) },
  ] },
  { name: "Build", pages: [
    { name: "Design a feature", icon: "design", to: { type: "design", id: undefined }, about: "Draw it on the map with Claude, then agents build it", isHere: on("design") },
    { name: "Compare ways", icon: "attempts", to: { type: "attempts", id: undefined }, about: "Several agents try the same, and you keep the best", isHere: on("attempts") },
  ] },
  { name: "Check", pages: [
    { name: "Review", icon: "review", to: { type: "pulls" }, about: "See what a change does before you keep it", isHere: on("pulls", "run") },
    { name: "Speed", icon: "speed", to: { type: "speed" }, about: "Which commit made a page slower", isHere: on("speed") },
    { name: "Proofs", icon: "proven", to: { type: "promises" }, about: "What is true for every possible input", isHere: on("promises") },
    { name: "Rules", icon: "rules", to: { type: "rules" }, about: "What agents must never do in your code", isHere: on("rules") },
  ] },
  { pages: [{ name: "Setup", icon: "setup", to: { type: "setup" }, about: "How your app is started, for live pages and demos", isHere: on("setup") }] },
];

const isMac = /Mac/.test(navigator.platform);

export function Sidebar({ repo, route, onSearch }: { repo: string; route: Route; onSearch: () => void }) {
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
      {PAGES.map(({ name, pages }, index) => <div key={index} className="pages" role={name && "group"} aria-label={name}>
        {name && <h2>{name}</h2>}
        {pages.map(({ name, icon, to, about, isHere }) => (
          <button key={name} title={about} aria-label={name} aria-current={isHere(route) ? "page" : undefined} onClick={() => { forgetDraft(); go(to); }}><Icon name={icon} /><span>{name}</span></button>
        ))}
      </div>)}
    </nav>
  );
}
