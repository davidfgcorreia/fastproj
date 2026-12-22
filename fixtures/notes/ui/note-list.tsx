"use client";
import useSWR from "swr";
import { send } from "@/lib/send";
import { refresh, useNotes } from "@/lib/use-notes";

export function NoteList() {
  const notes = useNotes("a", true);
  const suffix = "?all=1";
  const { data: members } = useSWR(notes.length ? `/api/members${suffix}` : null);
  const add = () => send("/api/notes", { method: "POST" }).then(refresh);
  const rename = (id: string) => fetch(`/api/notes/${id}`, { method: "PATCH" });
  return <button onClick={add} onDoubleClick={() => rename("1")}>{notes.length + members}</button>;
}
