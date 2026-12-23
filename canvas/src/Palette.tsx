import { useEffect, useMemo, useRef, useState } from "react";
import type { Graph } from "./api";
import { fit, wordsOf } from "./fit";
import { Icon, type IconName } from "./Icons";
import { go, type Route } from "./route";
import type { Task } from "./tasks";

type Entry = { key: string; name: string; note: string; kind?: string; icon?: IconName; run: () => void };
const RESULTS = 40;

const PLACES: { name: string; note: string; icon: IconName; to: Route }[] = [
  { name: "Home", note: "Start something, and see what is going on", icon: "home", to: { type: "home" } },
  { name: "Architecture", note: "The map of your app", icon: "map", to: { type: "repo", view: "architecture" } },
  { name: "Design a feature", note: "Draw it on the map with Claude", icon: "changed", to: { type: "design", id: undefined } },
  { name: "Ask a question", note: "About how the project works", icon: "map", to: { type: "repo", view: "architecture", ask: "" } },
  { name: "Files", note: "Your folders, risky files and missing tests", icon: "folder", to: { type: "repo", view: "modules" } },
  { name: "Review code", note: "A branch, open changes or a pull request", icon: "review", to: { type: "pulls" } },
  { name: "Compare ways", note: "Several agents try the same task", icon: "attempts", to: { type: "attempts", id: undefined } },
  { name: "Speed", note: "How fast your pages are, and what changed it", icon: "speed", to: { type: "speed" } },
  { name: "Improve a number", note: "An agent tries round after round", icon: "attempts", to: { type: "attempts", id: undefined, isNumber: true } },
  { name: "Safety net", note: "What is checked on every change, and what it stopped", icon: "proven", to: { type: "net" } },
  { name: "Proofs", note: "What is true for every possible input", icon: "proven", to: { type: "promises" } },
  { name: "Rules", note: "What must stay true in your code", icon: "rules", to: { type: "rules" } },
  { name: "Setup", note: "How your app is started", icon: "setup", to: { type: "setup" } },
];

/** Finds pages, blocks, files and tasks, and goes there. */
export function Palette({ graph, files, tasks, onClose }: { graph: Graph | undefined; files: Graph | undefined; tasks: Task[] | undefined; onClose: () => void }) {
  const [text, setText] = useState("");
  const [at, setAt] = useState(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);

  const everything = useMemo<Entry[]>(() => [
    ...(tasks ?? []).map((task) => ({ key: `task ${task.id}`, name: task.title, note: task.moment ? `${task.moment}. ${task.note}` : task.note, icon: "review" as const, run: () => go(task.route) })),
    ...PLACES.map(({ to, ...place }) => ({ key: `place ${place.name}`, ...place, run: () => go(to) })),
    ...(graph?.nodes ?? []).map((node) => ({ key: node.id, name: node.label, note: node.location.file, kind: node.kind, run: () => go({ type: "repo", view: "architecture", block: node.id }) })),
    ...(files?.nodes ?? []).map((node) => ({ key: node.id, name: node.label.split("/").at(-1) ?? node.label, note: node.label, icon: "folder" as const, run: () => go({ type: "repo", view: "modules", block: node.id }) })),
  ], [graph, files, tasks]);
  const words = wordsOf(text);
  const found = useMemo(() => {
    if (words.length === 0) return everything.filter(({ key }) => key.startsWith("task ") || key.startsWith("place ")).slice(0, 14);
    const scored = everything.flatMap((entry) => {
      // A path only counts when the name alone does not fit.
      const own = fit(entry.name, words) ?? (fit(entry.note, words) ?? NaN) + 20;
      return Number.isNaN(own) ? [] : [{ entry, own }];
    });
    const best = scored.sort((a, b) => a.own - b.own).slice(0, RESULTS).map(({ entry }) => entry);
    // Several words can be a question as well.
    return words.length > 1 ? [...best, { key: "ask", name: `Ask: ${text.trim()}`, note: "Claude reads the code and answers, for up to $0.50", icon: "map" as const, run: () => go({ type: "repo", view: "architecture", ask: text.trim() }) }] : best;
  }, [everything, text]);
  const index = Math.min(at, found.length - 1);
  const move = (by: number) => {
    const next = Math.max(0, Math.min(found.length - 1, index + by));
    setAt(next);
    list.current?.children[next]?.scrollIntoView({ block: "nearest" });
  };
  const choose = (entry: Entry | undefined) => { if (!entry) return; dialog.current?.close(); entry.run(); };
  return (
    <dialog ref={dialog} className="palette" aria-label="Search" onClose={onClose} onClick={(event) => { if (event.target === dialog.current) dialog.current?.close(); }}>
      <div className="ask-for"><Icon name="search" />
        <input
          autoFocus role="combobox" aria-expanded="true" aria-controls="found" aria-activedescendant={index >= 0 ? `found-${index}` : undefined} aria-label="Search" placeholder="Search pages, components, endpoints, files, tasks…"
          value={text} onChange={(event) => { setText(event.target.value); setAt(0); }}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown") { event.preventDefault(); move(1); }
            if (event.key === "ArrowUp") { event.preventDefault(); move(-1); }
            if (event.key === "Enter") { event.preventDefault(); choose(found[index]); }
          }}
        /><kbd>Esc</kbd>
      </div>
      <ul id="found" ref={list} role="listbox" aria-label="Results">
        {found.map((entry, position) => (
          <li key={entry.key} id={`found-${position}`} role="option" aria-selected={position === index} onMouseMove={() => setAt(position)} onClick={() => choose(entry)}>
            {entry.kind ? <i className="glyph" data-kind={entry.kind} /> : entry.icon && <Icon name={entry.icon} />}
            <span>{entry.name}</span><small>{entry.kind ? `${entry.kind} · ${entry.note}` : entry.note}</small>
          </li>
        ))}
      </ul>
      {found.length === 0 && <p className="quiet">Nothing has “{text}” in its name.</p>}
    </dialog>
  );
}
