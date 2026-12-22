import type { Change } from "./api";

export const CHANGE_WORDS: Record<Change, string> = {
  added: "Added",
  changed: "Changed",
  removed: "Removed",
  same: "Unchanged",
  "to-add": "Planned",
  "to-change": "To change",
};
