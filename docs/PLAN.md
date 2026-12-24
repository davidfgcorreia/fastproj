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

## Designing on the map, and tickets

Decided with the user on 2026-12-22.

**Design**
- The map has a *View / Design* switch. The separate design page goes away.
- Requirements are typed in a chat beside the map, on a block or box, or on a whole flow (row).
- Claude reads the code, asks multiple-choice questions only about what matters and the code does not answer, and then draws.
- New pages and components get a mockup in the app's own style. Changed ones show the real picture of today next to the mockup.
- Several designs are kept, each with a name. One can be built while another is designed.

**Tickets**
- The user presses *Create tickets*. Claude chooses the split, so that agents rarely touch the same files, and says which ticket waits for which.
- A ticket has: done when, blocks and files, agreed data formats, mockup, and a model that Claude picks and the user can change.
- The user can edit the tickets, and approves them once with *Start*.

**Work**
- Up to 3 agents at a time, each in its own copy. Finished tickets are joined into one feature branch.
- $30 for each ticket. The total is shown before the start and during the work.
- Tickets show on the map and on a board: To do, Working, Review, Needs you, Done.
- While agents work, the user can message one, pause and resume a ticket or the feature, and add tickets by hand.
- A ticket that cannot be finished becomes *Needs you*. Tickets that do not depend on it go on.
- Every ticket gets checks and an AI review. At the end the whole feature is tested, what broke between tickets is fixed, and the user reviews once.
- Nothing is published to GitHub by itself.

## Pages, tasks and reviewing (decided 2026-12-22)

- The pages are in a sidebar on the left. The bar on top has tasks only: first those that need somebody, with the reason, then those being worked on, then those ready for review. Finished and cancelled ones fold behind a button.
- **Files** is a map like Architecture: each folder is a box with arrows to the folders it uses. Zooming in shows its files, and a click on a file its code.
- **A review** opens on the whole project as boxes of modules. Boxes with changes have icons with counts: added, changed, removed, problems found. The others are faded. Zooming in shows the blocks.
- The sidebar on the right of a review has the demo, how to check it by hand, the problems found, checks and benchmarks. The buttons to decide are always in view at the bottom.

## Chosen on 2026-12-23

All seven are built, in this order.

1. **Tell me when I'm needed.** A desktop notification when an agent has a question, is stuck or is done. A click opens the page.
2. **What is new since I last looked.** A review that is opened again marks only what changed since the last visit, on the map and in the code.
3. **Follow the data.** Choose a page or a table and see the whole path, step by step, with the code of each step.
4. **Project rules.** Rules about which code may use which, checked on every run. An agent has to fix what breaks them. Rules can be suggested from the code.
5. **Project health.** The map marks files that change often, code without tests, circles between folders and code that nothing uses. Each one can become a ticket.
6. **Point at the live page.** Click an element of the running app and say what should change. The agent gets the element, a picture and the component.
7. **Several attempts.** Agents try the same goal in different ways, also to optimise something that is measured. They are compared side by side, and one is kept.

## Chosen on 2026-12-23, second round

All eight are built, in this order. Each one was tested and committed before the next. Speed is measured before and after on the template and on dub.

1. **Speed.** Opening the app, the map, a review and moving around must feel instant.
2. **Easier to use, and a better design.** Every page is understandable without explanation, and looks like the product of a large company.
3. **Automatic optimiser.** Improves one number round after round, each round from the best result so far.
4. **Combine attempts.** Takes the design of one and the speed of another.
5. **Learn from reviews.** Comments that repeat become suggested rules.
6. **Missing tests.** Agents write tests for the riskiest code that *Health* finds.
7. **Speed history.** Page speed and size over time, and which change made it slower.
8. **Explain this project.** A guided tour of the map.

## Third round, chosen by Claude on 2026-12-23

The user asked to go on without stopping for choices. Same way of working: one after the other, each tested and committed. All three are built.

1. **Ask about the project.** A question in plain words. The answer lights up on the map and names the lines that prove it.
2. **What looks different.** The pages that a change can affect, before and after, on a desktop and on a phone, with the differences marked.
3. **Usable by everyone.** Changed pages are checked for contrast, missing labels, and content that a phone cuts off.

## Promises that are proven (asked for on 2026-12-23)

- **A promise is a sentence** with the harm when it does not hold. The proof says the sentence word for word, and that is how the two are matched. Proofs live in the code of the project, in the form that each prover already has.
- **Provers for ordinary code**: CrossHair, Kani, LemmaScript with Dafny. Each has a fixed version and its own folder, and runs in the sandbox without a network. Rattle runs when `bazel` is there.
- **Four things can go wrong, and each is its own check**: no proof, a proof that fails, a proof that says too little (it survives every mistake made in the code), and a proof that was changed. Only the user can approve the last one.
- **What was broken before the task does not stop it**, unless the task was about exactly that.
- **Dafny's counterexamples are guesses**, so a failure there counts as *Not proven* and never as *Not true*.
- **Tried with real Claude agents** on a small shop: one corrected a page count that was wrong for `(2, 2)`, one wrote a new proof. $0.06 and $0.11. Finding promises cost $0.08.

## Easier to learn (asked for on 2026-12-23)

Four agents used the tool like people who had never seen it: one built something, one designed a feature, one judged finished work, one looked at every page of a large project. They agreed on this:

- Pages without a map all looked the same, and names such as *Attempts* and *Promises* were read as something else.
- A review did not say whether to accept. The worst problem was hidden behind the name of a command.
- The best features (follow the data, ask, live pages, health) were plain buttons that nobody noticed.
- A design that was not finished could not be found again.

What changed because of it:

- The sidebar is grouped by what you want to do: understand, build, check. *Attempts* is *Compare ways*, *Promises* is *Proofs*, and *Code health* has its own entry.
- Every page has an introduction with its own picture and three steps. *Home* has first steps, ideas that fit the project, and real screens of the app.
- *Show me an example* explains the map with one page of the project, for free.
- Every task has a verdict in plain words. A review opens with it, with the page before and after under a slider, and with four answers: problems, checks, speed and data.
- *Code health* colours the folders and names five files to begin with, with the reasons.
- A feature has a bar with its four stages, the next step and its cost. The map shows only its own blocks, Ctrl+Z takes back a change, and tickets are shown in the order in which they are built.
- An agent that finds that everything is there already is no longer sent back to change something. The user decides.

Four new agents then used the changed version in the same way. Most pages did better, and they found what was still wrong:

- *Ready to accept* was green although nobody had seen the changed page, or most tests had never run. A verdict now says *Nobody has seen it yet* with the pages, or *Hardly tested* with the number of tests, and offers to set up signing in.
- *Follow the data* told the wrong story when a request was missing on the map. Addresses that are chosen before the request, such as `fetch(to.url, { method: to.method })`, are found now. When nothing at the end of a way fits the name of the block, the panel says so and offers to ask Claude.
- The design page moved blocks by itself. Blocks now stay where they are, a new one goes to the row the user looks at, and its row can be chosen. What Claude changed is marked. A link that cannot be says why, Claude can be stopped, there is a redo, and tickets have a likely price from what earlier tasks have cost.
- *Review code* did not say that a branch had been reviewed already.

Known gaps: a block can be put in another row, but not dragged to a place of its own. A request whose address comes from another file or function is missing on the map. *No test* does not know tests that only talk to the running app.

## Every page needs a reason (asked for on 2026-12-23)

Each page was held against three questions: which question of the developer does it answer, does it answer it without being asked, and would anybody miss it?

| Page | The question it answers | What was done |
|---|---|---|
| Home | What do I want, and what waits for me? | Kept. Only the first task has a picture. What was typed, the model and the limit stay. |
| Architecture | How does it hang together? | Kept. |
| Files | Where is a mistake most likely? | *Code health* was the same map, so the two are one page. The plain map answered nothing. |
| Design a feature | What will be built? | Kept. |
| Compare ways | None of its own. It is a way to begin. | Left the sidebar. *Home* offers it, and *Speed* leads to *Improve a number*. |
| Review | May I keep this? | Kept. A test that broke is called by its name. While an agent works it says what it is doing, how far it is and what this usually costs, and the map shows what it changes. |
| Speed | Which page is slow today? | Began with an empty form, although every check of a task had measured pages. It now begins with those numbers, the slowest first, and measures all pages of the last commit in one go. |
| Rules, Proofs | What can no longer go wrong? | Two rare pages about one thing. They are part of *Safety net*. |
| Safety net (new) | Can I trust what comes back? | Shows what the checks and the reviewer stopped, what runs on every change, and which parts of the project nothing checks. |
| Setup | What can fastproj do with my app? | Began with the raw file. It now says what works, what is not proven and what is missing. It offered to add a way to sign in when it could sign in already. The file is folded below. |

The sidebar went from eleven pages to eight. All old addresses still work.

*Safety net* counts a check once for each task, however often it sent the agent back. It reads this from the record of each task, so it knows what happened before the page existed. A problem in the environment of a test counts as well, because nothing can tell it from a real one.

### What a new tester found in the new version (2026-12-23)

A tester who knew nothing about the changes used all pages on two projects. Pages that have something to show scored 7 to 9. On a project without tasks and without a setup, Speed, Review and Proofs still scored 2 or 3 for "I want to use this". Proofs stayed weak on both.

The worst finding was about the map. A tag such as `<LinkBuilder />` was linked to the first component with that name anywhere in the project, and components with one name were one block. On dub, about 320 of 2,824 links between components were wrong, and 206 of those were tags of libraries, such as `<Link>` of Next.js. A tag now stands for a component in its own file, then for one that the file uses, then for the only one in a file that it uses something from. Anything else comes from a library and makes no link. Compared with the import lines of dub, this keeps every right link but three. Those three get their component from their caller.

The component that most files use keeps the bare name, and the others say where they are: `LinkBuilder (links/[...link])`. When another one becomes the most used, their names change, and a review then shows them as removed and added.

*Follow the data* no longer draws a way that does not fit the name of the block. It offers what is on the same screen and does fit. `CreateLinkButton` leads to `LinkBuilder` and `POST /api/links`.

Pages that were empty on the first day now give something for free. *Review* lists the newest commits, so there is something to look at without a branch. *Speed* lists the pages that ask for the most data, read from the map, until something was measured. *Proofs* begins with functions that only calculate and whose names are about money, time or limits. It finds five on dub, and none on the template, where there are none. A name is only a hint, so it shows at most five.

*Speed* no longer counts what only a dialog asks for. The map knows which components stand inside a tag such as `<Modal>`, and a component called `ExportLinksModal` counts as a dialog as well. On dub the links page went from 29 requests to 16, with 13 more once a dialog is opened.

*Follow the data* shows the line with the tag. It showed the first line of the function around it, which proved nothing: on dub, 8 of 2,485 links between components showed the component, and now 2,318 do. All but five of the others hand it over without a tag, as in `icon: AppleLogo`. Long lines wrap.

*Design a feature* is drawn on dotted paper, and the app of today has no colours there. A table without a row of its own goes to the row that its last word names, so `DefaultDomains` is under *Domains*. On dub that moved 16 of 64 blocks out of *Other*.

Every task begins in a folder of its own, and its code was read again although it was the same. It is now recognised by what is in the files, so on dub the second folder takes 0.1 instead of 4.6 seconds. fastproj keeps the last 40 versions on the disk.

Known gaps: The requests that *Speed* counts still include some that wait for a click outside of a dialog.

## From an idea to an app (asked for on 2026-12-24)

The user wants to begin with an idea instead of a repo, and to know why an architecture can be trusted. What was agreed:

- **The user says what people do in the app**, as stories with screens to click through, and sets limits.
- **Every choice has evidence.** A decision card says why, what was not chosen, what speaks against it, when it is wrong, which real systems teach it, and what a test saw. Only a check that ran can make a card *tested*.
- **It is a loop.** One story at a time goes through design, build and test, and what is learned reopens a story or a card.

The first try is by hand, for a gym app: `examples/gym` with the cards, the checks (`check.sh`, and `app/rush.ts` against the running app) and the page made from them (`bun page.ts`). `library/systems.json` has ten real systems, each read at its source, except Prime Video, which was read in a report by InfoQ. `app/start.sh` runs a thin version with screens for members and for the gym on port 7760. The user decided that a class is used when the member comes, that they can cancel until it begins, and that a free place is held until who waited longest confirms. Nothing of this is in fastproj itself yet.
