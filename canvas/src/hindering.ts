import type { Obstacle, PageSpeed } from "./api";

export type OnPages = { obstacle: Obstacle; paths: string[] };

/** The same thing on several pages is one problem. It is only new when it is new on each of them. */
export function obstaclesOf(pages: Pick<PageSpeed, "path" | "obstacles">[]): { made: OnPages[]; old: OnPages[] } {
  const all = new Map<string, OnPages>();
  for (const { path, obstacles = [] } of pages) for (const obstacle of obstacles) {
    const key = `${obstacle.kind} ${obstacle.what}`;
    const known = all.get(key);
    if (known) { known.paths.push(path); known.obstacle = { ...known.obstacle, was_there: known.obstacle.was_there || obstacle.was_there, is_only_on_phone: known.obstacle.is_only_on_phone && obstacle.is_only_on_phone }; }
    else all.set(key, { obstacle, paths: [path] });
  }
  const found = [...all.values()];
  return { made: found.filter(({ obstacle }) => !obstacle.was_there), old: found.filter(({ obstacle }) => obstacle.was_there) };
}

const TASKS: Record<Obstacle["kind"], string> = {
  contrast: "This text is hard to tell from its background",
  name: "This has no name for a screen reader",
  label: "This field does not say what belongs in it",
  picture: "This picture has no alt text",
  cut: "This is wider than the screen of a phone (390 pixels), so the page scrolls sideways",
};

export const requestFor = (made: OnPages[]) => `Fix what makes these pages hard to use. Change nothing else.\n\n${made.map(({ obstacle, paths }) => `- ${TASKS[obstacle.kind]}: ${obstacle.what}. ${obstacle.detail ? `${obstacle.detail} ` : ""}Page: ${paths.join(", ")}${obstacle.is_only_on_phone ? ", on a phone" : ""}`).join("\n")}`;
