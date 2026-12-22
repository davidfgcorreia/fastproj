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

The repo needs at least one commit, because agents work in git worktrees. Runs are kept in `~/.local/share/fastproj`.

For live pages, add a `fastproj.toml` that says how to start your app. [fixtures/shop/fastproj.toml](fixtures/shop/fastproj.toml) is a complete example.

You cannot draw a feature in the browser yet. Until then, start a run by posting a design such as [fixtures/totals-design.json](fixtures/totals-design.json):

```sh
jq '{design: .}' fixtures/totals-design.json |
  curl -H 'content-type: application/json' -H 'x-fastproj-key: KEY' -d @- http://127.0.0.1:7700/api/runs
```

## Develop

`cargo test` runs everything. The run tests use a fake agent, so they cost nothing. The plan is in [docs/PLAN.md](docs/PLAN.md).
