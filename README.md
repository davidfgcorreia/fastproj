# fastproj

See your code as a graph, hand features to Claude Code agents, and review what they build on the same graph with the new pages running live.

## Set up

Needs Linux, Rust, Node with pnpm, git, [bubblewrap](https://github.com/containers/bubblewrap), and these two commands on your `PATH`:

- `claude`, signed in to your account
- `codegraph` (`npm i -g @colbymchenry/codegraph`)

```sh
(cd canvas && pnpm install && pnpm build)
cargo install --path .
```

## Use

```sh
fastproj open path/to/repo
```

Open the address it prints. The address holds a key, so that only your browser can use the server.

fastproj, its agents and their checks together use at most 75% of your processor. Change that with `--cpu 50`, or turn it off with `--cpu 100`. The limit needs systemd. Without it, fastproj says so when it starts.

*Home* asks what you want to change. Write it down and choose how: one agent builds it now, you design it first, or several agents try it in different ways. Below that is what waits for you, each task with a picture, a verdict and the reason for it. *First steps* take you from an example to your first accepted change.

The pages are on the left. Press Ctrl+K to find any page, component, endpoint, file or task by name and go there. The bar on top shows every task by its state: what needs you comes first, then what is being worked on, what is ready for you, and what is finished. Press the bell to be told on your desktop when a task needs you or is ready while you look at something else. The page has to stay open in a tab, whose title shows how many tasks need you.

The repo needs at least one commit, because agents work in git worktrees. Your own folder only changes when you merge a run, save a `fastproj.toml` from *Setup*, or change the rules. Runs are kept in `~/.local/share/fastproj`.

1. **Look at the map.** *Architecture* shows the app as a grid. Each row is something the app is about, such as accounts or orders, and the columns go from pages and components to the API and the data. From far away each box lists what is in it, and pointing at one shows what it works with. *Display* brings back what the map leaves out, such as buttons and icons. Click a box or zoom in to see its blocks and how they are connected. With a `fastproj.toml`, each React component and page shows what it looks like in the running app, and *Show live* opens a page right there. In a live page, press *Ask for a change* and click what should be different. An agent gets your words, a picture of the page as you see it, and the component it comes from. Select a block to see its whole code and which pages can notice a change there, and press *Follow the data* to go from the page to the table one step at a time, with the code of each step. *Files* shows your folders as boxes. Point at one to see which folders it uses and which use it, and click it to see its files and their code. *Health* marks files that change often, that no test reaches or that nothing uses, and folders that use each other in a circle, and lets an agent take care of one. *Take a tour* on the first page lets Claude explain the important parts, one stop after the other, while the map lights up what each one is about. It costs up to $1.50 and is kept. *Ask a question* answers in plain words, shows the way on the map, and lists the lines of code that prove it. You can also type the question in the search field (Ctrl+K). An answer costs up to $0.50.
2. **Design on the map.** Switch the map from *View* to *Design* and say what you want: beside the map, or about a block, a box or a whole row that you click first. Claude reads the code, asks you multiple-choice questions about what matters, and draws the feature on the map. New pages and components get a mockup in your app's style, and changed ones show how they look today next to how they will look. You can change everything by hand. Each feature is kept under its own name.
3. **Create tickets.** Claude splits the design so that agents rarely touch the same files, and writes down the data formats they have to agree on. Read and change the tickets, add your own, and press *Start the agents*. Up to three work at the same time, each in its own copy. You follow them on the map or on a board, and you can write to one, pause it, or pause all.
4. **Wait, or don't.** Checks run by themselves, and an agent whose work fails them is sent back until they pass. Another agent reviews each ticket. A finished ticket takes in what the others made and is checked again before it joins the feature, so the feature never holds work that failed. A ticket that cannot go on says *Needs you*, and the others continue. At the end one agent reads everything together, and the whole feature is tested, shown in a demo and measured.
5. **Review.** A review opens on the whole project. Icons show where something was added, changed or removed, where a problem was found, and which unchanged pages can notice the change. The rest is faded. When you open a review again after the agent went on, it first shows only what is new since your last look. Click a box to see what changed in it, and *Show live* loads a changed page right there, signed in and with the data of the demo. *Ask for a change* in it sends what you click, with your words, to the agent of the review. Changed components and pages show how they looked before and how they look now, with the same data. The bar on the right has a demo you can play, steps to check it yourself, the problems found, the checks, pictures and the speed of the pages before and after, and what the agent used. Click the sign in front of a line in a diff to comment on it, and send all your comments to the agent at once. *How pages look* compares pictures of the pages from before and after, on a computer and on a phone, and frames what is different. *Usable by everyone* lists what the change made hard to use: pale text, buttons and fields without a name, pictures without a description, and pages that are wider than a phone. The agent can fix them.
6. **Fix or dismiss findings.** A second agent reviews the finished code, and knows everything you asked for, also what you said after the design. Choose the findings to fix, and the first agent goes back to work.
7. **Take it over.** *Accept* puts the work on the branch you are on, as one merge commit. It tells you about conflicts first, which the agent can settle in its own copy, and never touches what you have not committed. Or open a pull request: you see everything that will be published before it is sent.

*Review* does the same for code that is already finished: a branch, changes you have not committed, or an open pull request from GitHub. It works on a copy, so your folder stays as it is. Pull requests need [`gh`](https://cli.github.com), signed in.

*Compare ways*, on *Home*, gives the same task to two to four agents, each in another way or with another model. Write the ways yourself or let Claude suggest them. You can also give a command that prints a number, such as a benchmark or the size of a build. It runs three times on the old code and three times on the new code, and an agent goes on until the number is clearly better or reaches your target. You then see the demos, the number, the speed of the pages, the problems found, the size of the change and the cost side by side. *Keep this one* stops the others and opens its review. The others stay until you delete them, so you can still change your mind. You can start this from a selected block and from *Ask for a change* too. When you like the look of one and the speed of another, *Take the best of two* starts one more agent, which begins with everything from the first and brings over what you ask for from the second.

*Improve a number* on the same page goes on by itself. An agent makes one improvement, the number is measured three times, and the next round starts from the best result so far and knows what the earlier ones tried. It stops when your goal is reached, when two rounds in a row found nothing better, or after the number of rounds you allow. A round that changes a file which your command names waits for you, because it could have changed how the number is measured.

While agents work, the planned blocks are in the graph, and each one shows who is reading or editing it. *Delete this run* removes a run with its worktree and branch.

Demos and speed measurements need Chrome or Chromium, and databases need podman or docker. The Chromium from `npx playwright install chromium` works too.

## Tell it how to run your app

*Safety net* answers whether you can trust what comes back. It shows what the checks and the reviewer have stopped in your tasks, what runs on every change, and which parts of your project have no tests or no style check. An agent can close such a hole. Its other two parts are *Rules* and *Proofs*.

*Proofs* begins with functions of yours that calculate with money, time or limits. It holds sentences that are true for every possible input, such as "a discount never makes a price negative". A test tries a few examples. A promise is proven with mathematics, by a prover that reads your ordinary code: CrossHair for Python, Kani for Rust, and Dafny through LemmaScript for TypeScript. fastproj downloads a prover into its own folder when you ask for it (0.1 to 1.1 GB). You can write a promise yourself, add it to a block of a design under *Always true*, or let Claude look for some (up to $1). An agent then writes the proof. The work only counts as ready when

- the prover confirms it. When it does not hold, you see the input that breaks it.
- the proof notices small mistakes that fastproj makes in the code. A proof that notices none says nothing.
- no proof that was there before is gone or says something else. You decide about each change.

A prover only follows logic. It cannot say anything about databases, requests or what a screen shows. In TypeScript, numbers count as whole numbers. When a prover gives up, the promise is shown as *Not proven*, which does not mean that it is wrong. Proofs in [Rattle](https://github.com/anthropics/rattle), a language made for this, are found and checked too, once you have built Rattle and installed Bazel. That takes hours, and has only been tested with a stand-in for its compiler.

*Rules* holds what must stay true in your project, such as "pages never use the database directly". fastproj suggests rules that your code already follows. Agents are told all of them, and work that breaks one goes back to the agent. The rules are in `fastproj-rules.toml`.

When you keep telling agents the same thing, *Rules* can find it. *Find rules in my comments* sends what you wrote in reviews to Claude, together with the findings that you sent back or dismissed. It suggests a rule only when you said the same about at least two tasks, and shows where you said it. *Not a rule* stops a suggestion for good. This costs up to $1, so it only runs when you ask.

*Files* colours each folder by how likely a mistake is there, names the files to begin with, and offers to let an agent write tests for the riskiest files that no test reaches. The agent may only change tests. When it says it is done, fastproj makes small mistakes in the code, such as `===` for `!==`, and runs your tests after each one. The agent has to go on when the tests miss more than half of the mistakes in a file. The review lists the ones that nobody noticed. The mistakes are only shown to the tests, and your files never have them. fastproj makes at most five for each file and stops after five minutes, so in a project with slow tests it tries fewer.

*Speed* lists your pages with the slowest first, and which request each one waits for. The numbers come from the checks of your tasks, and *Measure them all now* takes new ones from your last commit. Before anything is measured, it lists the pages that ask for the most data when they open, as your code says it. It also shows how long your pages took to show in earlier commits, and which commit made them slower. fastproj installs and starts a few commits, one after the other, and then goes into the parts where something changed until one commit is left. It then measures that commit and the one before it in turns, so that other work on your computer does not decide the result. From there an agent can fix it. A commit takes about 20 seconds in a small project. It needs a `fastproj.toml`, and uses the one you have today for all commits.

Live pages, demos and speed need a `fastproj.toml` in the repo. *Setup* lets Claude write it, and starts the app to show that it works. Commit the file, because runs start from your last commit.

To write it yourself, start from [fixtures/shop/fastproj.toml](fixtures/shop/fastproj.toml), which is a complete example.

| Part | What it is for |
| --- | --- |
| `[[services]]` | A program to start: `name`, `command`, and optionally `dir` and `env`. The one that serves the pages has `pages = true`. |
| `[[containers]]` | A database or similar, started with podman or docker for each check and preview: `name`, `image`, `env`, `sockets` and `ready`. |
| `[[prepare]]` | Commands that run before checks and previews, such as migrations: `command`, and optionally `dir`. |
| `[[browser_tests]]` | Tests that need the whole app, such as Playwright: `command`, and optionally `dir` and `env`. They run against a fresh app after the other checks, and a check with the same command does not run a second time. They have network access, like live pages. |
| `[env]` | Variables for checks, services and prepare commands. |

In commands and variables, `{port}` is a free port for the service, `{data}` is an empty folder for this preview, and the name of a service or container is its address or socket folder.

Checks have no network, so they reach a container through its socket:

```toml
[[containers]]
name = "db"
image = "docker.io/library/postgres:18-alpine"
env = { POSTGRES_PASSWORD = "local", POSTGRES_DB = "app" }
sockets = "/var/run/postgresql"
ready = "pg_isready -h 127.0.0.1"

[env]
DATABASE_URL = "postgresql://postgres:local@localhost/app?host={db}"

[[prepare]]
dir = "backend"
command = "uv run alembic upgrade head"
```

## What the graph understands

| | |
| --- | --- |
| Pages | Next.js, TanStack Router, React Router and route tables |
| Requests | `fetch`, `useSWR`, axios-like clients, generated clients, `httpx`, `requests`, `reqwest` |
| Endpoints | Next.js route handlers, FastAPI, Axum |
| Tables | SQL, Prisma, Drizzle, Supabase, SQLModel, SQLAlchemy, Django models |

A link is *proven* when the code names its target, and *guessed* when a part is only known while the app runs. A link that comes from a function most blocks go through, such as a login check, is hidden until you ask for it.

## What agents can and cannot do

Agents can read files, and edit, move and remove files in their own worktree. They can add dependencies. They have no other shell. Checks and previews run in a sandbox that hides your home folder, and checks have no network. Previews do have network access and can read files outside your home folder.

## Develop

`cargo test` runs everything but the logic of the canvas, which has `bun test` in `canvas`. The run tests use a fake agent, so they cost nothing. The plan is in [docs/PLAN.md](docs/PLAN.md).
