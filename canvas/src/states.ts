import type { Run, State } from "./api";

export const STATE_WORDS: Record<State["name"], string> = {
  queued: "Setting up",
  working: "Building",
  checking: "Checking",
  ready: "Ready",
  "needs-you": "Needs you",
  cancelled: "Cancelled",
};

export const isInProgress = ({ state }: Run) =>
  state.name === "queued" || state.name === "working" || state.name === "checking";
