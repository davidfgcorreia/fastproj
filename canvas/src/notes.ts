import { useEffect, useState } from "react";

/** What the user has to say about a line of a diff. */
export type Note = {
  id: string;
  file: string;
  /** The number in the new version. A line that was taken away has the number of the one that follows. */
  line: number;
  /** The line itself with its sign, because numbers move when the agent goes on. */
  code: string;
  text: string;
};
export type Notes = { items: Note[]; add: (note: Omit<Note, "id">) => void; remove: (id: string) => void; clear: (sent: Note[]) => void };

/** Kept in the browser until they are sent, one list per run. */
export function useNotes(runId: string): Notes {
  const name = `notes:${runId}`;
  const [items, setItems] = useState<Note[]>(() => JSON.parse(localStorage.getItem(name) ?? "[]") as Note[]);
  useEffect(() => {
    if (items.length > 0) localStorage.setItem(name, JSON.stringify(items));
    else localStorage.removeItem(name);
  }, [name, items]);
  return {
    items,
    add: (note) => setItems((old) => [...old, { ...note, id: crypto.randomUUID() }]),
    remove: (id) => setItems((old) => old.filter((note) => note.id !== id)),
    // What was written while the others were on their way stays.
    clear: (sent) => setItems((old) => old.filter((note) => !sent.some(({ id }) => id === note.id))),
  };
}

/** The notes as one instruction. */
export function instruction(notes: Note[]): string {
  const place = ({ file, line, code }: Note) => {
    const text = code.slice(1).trim();
    const where = code.startsWith("-") ? `${file}, before line ${line}, about the removed line` : `${file}:${line}`;
    return text ? `${where} \`${text}\`` : where;
  };
  const list = notes.map((note, index) => `${index + 1}. ${place(note)}\n${note.text.trim()}`);
  return `I looked at your changes. Take care of each of these comments, and say what you did about each.\n\n${list.join("\n\n")}`;
}
