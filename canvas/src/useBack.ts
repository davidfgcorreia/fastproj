import { useEffect, useRef } from "react";

/** Esc leads out again, unless it closes something else or belongs to what is being written. */
export function useBack(goBack: () => void) {
  const latest = useRef(goBack);
  latest.current = goBack;
  useEffect(() => {
    const press = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (document.querySelector("dialog[open], :popover-open") || (event.target instanceof HTMLElement && event.target.closest("input, textarea, select"))) return;
      latest.current();
    };
    window.addEventListener("keydown", press);
    return () => window.removeEventListener("keydown", press);
  }, []);
}
