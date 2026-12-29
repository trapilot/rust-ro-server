---
name: ro-workspace-setup
description: Check out and build the RO server and client repos together in a worktree run. Use at the start of every coding run on rust-ro-server or rust-ro-client, before reading or editing code.
visibility: workspace
visible-to:
  - workspace-members
config:
  scope: workspace
  tags:
    - ro
    - workspace
    - graphify
---

The game is two Rust workspaces that must sit side by side, because the client
depends on server crates by relative path (`rust-ro-client/Cargo.toml`
patches `packets`, `models`, `movement` to `../rust-ro-server/lib/...`).

## 0. Run the mechanical part on a cheap model

Checkout and the first build are mechanical and produce a lot of output. Do not
run them yourself. Start one subagent with the Agent tool, `model: haiku`, and
give it this brief:

> In the current directory, do section 1 of skill ro-workspace-setup (check out
> <server only | server and client>), then section 1b for each checked-out repo
> (graph + config copy). Then, for each checked-out repo, run the first build from
> section 4 (server: `cargo build`; client: `cargo build --workspace --all-targets`),
> with output redirected to `build-<repo>.log`. Do not edit code or config, do not
> fix build errors, and do not run tests. Report back in at most 10 lines: the
> branch of each worktree, the `ro-graph` line and which config files were copied
> per repo, and for each build either OK or the first 20 error lines from the log.

Keep only its report in context. If the subagent tool is unavailable, run
the steps yourself, still with output redirected to a log file. Then continue
with section 2 yourself. Build errors and anything that needs a decision stay
with you, not the subagent.

## 1. Check out both repos as siblings

Run from the task working directory (do not cd into a repo first):

```bash
multica repo checkout https://github.com/trapilot/rust-ro-server
multica repo checkout https://github.com/trapilot/rust-ro-client
ls   # expect: rust-ro-server/  rust-ro-client/
```

Even for a server-only task, check out only the server. For any client task,
always check out both, or the client will not compile.

`multica repo checkout` creates a git worktree on a fresh branch. Work on that
branch. Never commit on `master`.

## 1b. Right after checkout: rebuild the graph, copy the config

A fresh worktree has no graph and no local config (both are gitignored). For each
checked-out repo, from the task directory:

```bash
ro-graph rust-ro-server                     # graph of this worktree's HEAD
cp -n rust-ro-server/config.template.json rust-ro-server/config.json
ro-graph rust-ro-client                     # client tasks only
cp -n rust-ro-client/config.sample.json rust-ro-client/config.json
```

`cp -n` never overwrites an existing `config.json`. Re-run `ro-graph <repo>` whenever
HEAD changes under you (rebase, pull, switching branch).

Then, before coding or running tests, edit the copied `config.json` if the task
needs it (a port, packetver, log level, a game rate the test depends on). It is a
local file: never commit it. If the spec changes a default that ships with the
repo, edit `config.template.json` / `config.sample.json` instead and say so in the PR.

## 2. Read the repo rules first

Claude Code starts in the task directory, not the repo root, so repo-level
`CLAUDE.md` is not guaranteed to be in context. Read it explicitly:

- Server: `rust-ro-server/CLAUDE.md`, `rust-ro-server/.claude/rules/comments.md`
- Client: `rust-ro-client/docs/internal/architecture.md` (+ `rendering.md`,
  `ui-system.md`, `packets.md` when relevant)

## 2b. Find code with graphify first (owner rule, 2026-12-04)

Do this yourself, in every checked-out repo, before the first grep, glob or whole-file read:

1. The graph is already in the checkout from section 1b (`ro-graph <repo>`; if you skipped 1b or
   HEAD changed, run it now from the task directory). Never run `graphify update` yourself.
2. From the repo root, locate code by symbol: `graphify explain "<Symbol or file.rs>"` (where it is, who
   calls it, what it uses), `graphify path "<A>" "<B>"`, or `graphify query "<keywords>" --budget 1500`.
   Use real names; explain beats a long question. Then read only the lines it points to.
3. Use grep only for what the graph does not answer (strings, config values, generated packets and
   skills, which are left out of the graph). The code wins over the graph.
4. In the issue report, add one line: what graphify found for you, or that it did not help.

## 3. Toolchains (pinned by each repo's rust-toolchain.toml)

| Repo | Toolchain | Note |
|---|---|---|
| rust-ro-server | `1.100.1` stable | |
| rust-ro-client | `1.100.1` stable | also compiles server `lib/packets`, `lib/models`, `lib/movement` |

`rustup` picks the right one automatically when you run cargo inside the repo
directory. Always `cd` into the repo before cargo.

## 4. Build and test commands

Server:
```bash
cd rust-ro-server
cargo build                                  # config.json comes from section 1b (CI copies it too)
cargo test --features unit_tests             # fast, no DB
# Integration tests start PostgreSQL through testcontainers, so they need Docker.
# Only run them if `docker info` succeeds:
# cargo test --features integration_tests
```

Client:
```bash
cd rust-ro-client
cargo build --workspace --all-targets
cargo test --workspace
```

The client cannot be run visually on the runtime: there is no GPU, no display,
and no game assets (`data/data.grf` is never committed). Verify client work with
unit tests (UI tests run without GPU via `UiContext` + `StateCache`), the
headless tools, and `cargo build`. Say so in your report.

## 5. Build cost

Rust builds are slow. Prefer `cargo check -p <crate>` and `cargo test -p <crate>`
while iterating, then one full `cargo build` + `cargo test` before delivery.
If `RUSTC_WRAPPER=sccache` is set in the environment, keep it.

## 6. Never

- Never read `rust-ro-server/lib/packets` or `rust-ro-server/lib/skills` in full:
  they are generated and huge. Grep for the struct you need.
- Never commit `config.json`, `data/`, game assets, or secrets.
