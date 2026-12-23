import { useEffect, useState } from "react";

export type Route = { type: "repo"; view: "architecture" | "modules" } | { type: "design"; id: string | undefined } | { type: "pulls" } | { type: "setup" } | { type: "rules" } | { type: "attempts"; id: string | undefined } | { type: "run"; id: string };

function read(): Route {
  const hash = new URLSearchParams(window.location.hash.slice(1));
  const id = hash.get("run");
  if (id) return { type: "run", id };
  const view = hash.get("view");
  if (view === "design") return { type: "design", id: hash.get("feature") ?? undefined };
  if (view === "attempts") return { type: "attempts", id: hash.get("group") ?? undefined };
  if (view === "pulls" || view === "setup" || view === "rules") return { type: view };
  return { type: "repo", view: view === "modules" ? "modules" : "architecture" };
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
    route.type === "run" ? { run: route.id } : route.type === "design" && route.id ? { view: "design", feature: route.id } : route.type === "attempts" && route.id ? { view: "attempts", group: route.id } : { view: route.type === "repo" ? route.view : route.type },
  ).toString();
}
