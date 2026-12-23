import { useEffect, useState } from "react";

/** `block` is what a page of the code goes to when it opens. */
export type Route = { type: "home" } | { type: "repo"; view: "architecture" | "modules"; block?: string; isTour?: boolean; /** Shows how one page works, step by step. */ isExample?: boolean; /** A question to write down, which can be empty. */ ask?: string } | { type: "design"; id: string | undefined } | { type: "pulls" } | { type: "setup" } | { type: "net" } | { type: "rules" } | { type: "promises" } | { type: "speed" } | { type: "attempts"; id: string | undefined; /** Opens the form that improves one number. */ isNumber?: boolean } | { type: "run"; id: string };

function read(): Route {
  const hash = new URLSearchParams(window.location.hash.slice(1));
  const id = hash.get("run");
  if (id) return { type: "run", id };
  const view = hash.get("view");
  if (view === "design") return { type: "design", id: hash.get("feature") ?? undefined };
  if (view === "attempts") return { type: "attempts", id: hash.get("group") ?? undefined, isNumber: hash.has("number") };
  if (view === "pulls" || view === "setup" || view === "net" || view === "rules" || view === "promises" || view === "speed") return { type: view };
  if (view === "modules" || view === "architecture") return { type: "repo", view, block: hash.get("block") ?? undefined, isTour: hash.has("tour"), isExample: hash.has("example"), ask: hash.get("ask") ?? undefined };
  return { type: "home" };
}

export function useRoute() {
  const [route, setRoute] = useState(read);
  useEffect(() => {
    const update = () => setRoute(read());
    window.addEventListener("hashchange", update);
    return () => window.removeEventListener("hashchange", update);
  }, []);
  return route;
}

export function go(route: Route) {
  window.location.hash = new URLSearchParams(
    route.type === "run" ? { run: route.id } : route.type === "design" && route.id ? { view: "design", feature: route.id } : route.type === "attempts" && route.id ? { view: "attempts", group: route.id } : route.type === "attempts" && route.isNumber ? { view: "attempts", number: "" } : route.type === "repo" && route.ask !== undefined ? { view: route.view, ask: route.ask } : route.type === "repo" && route.isExample ? { view: route.view, example: "" } : route.type === "repo" && route.isTour ? { view: route.view, tour: "" } : route.type === "repo" && route.block ? { view: route.view, block: route.block } : { view: route.type === "repo" ? route.view : route.type },
  ).toString();
}
