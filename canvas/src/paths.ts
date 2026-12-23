/** Agents and tools name files by their full path inside the worktree. People know them by their path in the repo. */
export const relative = (text: string, workspace: string) => text.replaceAll(`${workspace.replace(/\/$/, "")}/`, "");

/** The name of a file for a list. Many are called `index.tsx` or `page.tsx`, so those keep their folder. */
export function fileName(path: string): string {
  const parts = path.split("/");
  return parts.slice(/^(index|page|page-client|layout|route|mod|__init__)\./.test(parts.at(-1) ?? "") ? -2 : -1).join("/");
}
