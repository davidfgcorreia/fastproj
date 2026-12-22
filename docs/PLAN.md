# fastproj plan

Draw a feature on the graph of your code, let agents build it, then review the result on the same graph with the new page running live inside it.

## Done means

This scenario passes, start to finish, on a repo that has a React frontend, a Python service, a Rust service and a SQL database:

1. Open the repo. The graph shows its modules, tables, endpoints and pages, and the links between them across languages.
2. Draw `orders table -> monthly totals -> GET /api/totals -> Totals page` and press Build.
3. Agents build it in isolated worktrees while their progress shows on the blocks.
4. The graph shows what was added, changed and removed. The Totals page runs live inside its block, with real data.
5. The report has a demo video, "how to check" steps, and before/after numbers.
6. The review has findings pinned to blocks and lines. One is sent back to an agent and comes back fixed.
7. One click opens a GitHub PR with the summary and inline comments.

## Decided

| Topic | Decision |
|---|---|
| Analyzed languages | TypeScript, Python, Rust |
| User | One person, on their own machine |
| Report | App performance, agent performance, code quality, visual demo, how to check |
| Review | In the tool and on GitHub PRs |
| Agents | Claude Code on the user's Claude account, behind an adapter. Other runners are low priority |
| Spending limit | $30 per agent run, configurable |
| Code graph | Reuse an existing tool such as CodeGraph where it passes the phase 1 test |
| Rules | Enforced by Claude Code hooks, not by asking the model to remember |

## Architecture

One local TypeScript server and one browser app.

| Part | Job | Choice |
|---|---|---|
| Analyzer | Repo to graph | tree-sitter for all three languages, plus framework rules for routes, queries and pages |
| Store | Graphs, designs, runs, findings | SQLite |
| Canvas | View, draw, review | React and React Flow, with automatic layout |
| Orchestrator | Design to tasks to agent runs | State machine that survives a restart |
| Runner | Start and stream one agent | `claude -p` with JSON streaming. Same interface for `codex exec` and `opencode run` |
| Preview | Run the changed app | One dev server per worktree on its own port, shown in the page's block |
| Evidence | Demo and numbers | Playwright video, plus benchmarks on the base and changed versions |
| Reviewer | Findings | Separate agent that did not write the code, with structured output |
| GitHub | Publish | `gh` |

## Core data

- **Node:** module, table, process, endpoint, page, component or external service.
- **Edge:** imports, calls, HTTP request, reads, writes or renders. Each edge stores the file and line that prove it, and whether it is `proven` or `guessed`. Guessed edges look different on screen.
- **Design:** a set of proposed changes on top of a graph. Each new block has inputs, outputs, rules and acceptance checks.
- **Task:** one or more blocks given to one agent, with the files it owns and the contracts it must meet.
- **Run:** `queued -> working -> checking -> reviewing -> ready -> accepted`, or `needs you`, `failed`, `cancelled`.
- **Finding:** severity, block, file and line, explanation, suggested fix, status.

Current code, a design and a finished run all use the same graph format. The visual review is therefore a comparison of two graphs, and it can also show where agents built something different from the drawing.

## Rules

- Code an agent wrote (checks, previews, dependency installs) runs in a bubblewrap sandbox. It sees its worktree, the toolchains and the network, but no personal files. It can still reach services on your machine over the network.
- The untouched code decides which checks count. Failures that were there before do not block, and edited check scripts need you.
- Agents never touch your working copy. Nothing merges or gets pushed without your click.
- Contracts between blocks are fixed before agents start, so frontend and backend can be built in parallel.
- Each worktree gets its own ports and its own copy of the development database.
- Every run has a spending limit and a stop button.
- Benchmarks run repeatedly on both versions, and the report shows the spread. A difference inside the noise is reported as no change.
- "It works" needs evidence from the running app, never only the agent's word.

## Hooks

The tool installs these in every agent worktree. The commands come from the project's detected setup, so the agent never has to know them.

| When | What runs | Effect |
|---|---|---|
| Session starts | Load the task, contracts and owned files | The agent starts with the rules in context |
| Before an edit or command | Check file ownership and forbidden commands | Blocks the action and says why |
| After an edit | Format, lint and type-check the changed file | Errors go straight back to the agent |
| Agent tries to finish | Tests, contract checks and graph comparison | The agent cannot finish while these fail, up to a retry limit, then the run becomes `needs you` |

## Phases

The riskiest parts come first. Each phase ends in something you can use.

| # | Build | Passes when |
|---|---|---|
| 0 | Project setup and a sample app using all three languages, with a hand-written list of its true links | The sample app runs, and the list is checked in |
| 1 | Analyzer and graph view | Every link on the list is found, none is invented, and a deliberately removed link fails the test |
| 2 | One agent run from a hand-written design, in a worktree, streamed live | The totals feature works in the sample app. Stopping and restarting the server loses nothing |
| 3 | Visual review: graph comparison, code diff, live page in its block | The new page loads with real data beside the unchanged graph |
| 4 | Drawing: blocks, contracts, splitting into tasks, several agents | The totals feature is built from a drawing alone |
| 5 | Report: demo video, how to check, three kinds of benchmark | A planted slowdown is caught, and an unchanged version reports no change |
| 6 | Review findings, "fix this" loop, GitHub PR | Planted bugs are found, one is fixed by an agent, and a PR appears on a test repo |
| 7 | Codex and OpenCode runners, large repos, polish | The same feature is built by a second agent, and a large real repo stays smooth |

Phases 0 to 6 are built. The pull request of phase 6 has only been tested against a stand-in for GitHub. Phase 7 has large repos (tested on one with 2,200 source files), but no runners other than Claude Code.

Added since: Claude draws a design from a sentence, Claude writes `fastproj.toml` and proves it, live pages open signed in, and branches, uncommitted changes and open pull requests can be reviewed. The graph shows which agent is at which block. A project's own browser tests run against its app. A finished run can be merged into the user's branch, and its agent settles conflicts.

## Known risks

- **Links across languages.** Matching a `fetch("/api/x")` to a Python or Rust route is reliable for literal paths and weak for computed ones. Those are marked as guessed.
- **Frameworks.** The first set is React/Next.js, FastAPI, Axum and SQL. Others need their own rules.
- **Live pages.** Pages that need a login or refuse to load in a frame need a per-project setup step, or fall back to the demo video.
- **Whole pages, then components.** Showing a page live is straightforward. Showing one component alone needs sample inputs, so it comes later.

## Not in the first version

Accounts, hosting, several users at once, and automatic merging.
