/** Agents and tools name files by their full path inside the worktree. People know them by their path in the repo. */
export const relative = (text: string, workspace: string) => text.replaceAll(`${workspace.replace(/\/$/, "")}/`, "");
