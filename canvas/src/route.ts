import { useEffect, useState } from "react";

export type Route = { type: "repo"; view: "architecture" | "modules" } | { type: "design" } | { type: "pulls" } | { type: "setup" } | { type: "run"; id: string };

function read(): Route {
  const hash = new URLSearchParams(window.location.hash.slice(1));
  const id = hash.get("run");
  if (id) return { type: "run", id };
  const view = hash.get("view");
  if (view === "design" || view === "pulls" || view === "setup") return { type: view };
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
    route.type === "run" ? { run: route.id } : { view: route.type === "repo" ? route.view : route.type },
  ).toString();
}
