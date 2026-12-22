import { go } from "./route";

/** The same map, to look at or to design on. */
export const ModeSwitch = ({ mode }: { mode: "view" | "design" }) => (
  <span className="switch" role="group" aria-label="Mode">
    <button aria-pressed={mode === "view"} onClick={() => go({ type: "repo", view: "architecture" })}>View</button>
    <button aria-pressed={mode === "design"} onClick={() => go({ type: "design", id: undefined })}>Design</button>
  </span>
);
