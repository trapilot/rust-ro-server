---
name: ro-delivery
description: How to finish a Multica run on the RO repos - branches, commits, checks, pull requests, and the issue report. Use before you push or report back on any rust-ro-server or rust-ro-client task.
config:
  scope: workspace
  tags:
    - ro
    - delivery
    - pr
    - gate-g8
---

PR Handover Process and G8 Review Gate: Ensure complete TDD evidence, cross-link PRs when changes affect both repositories, provide clear reports, and follow the correct status transition workflow.

## Before pushing

Once, at the final checkpoint (skill ro-tdd section 3, step 5); not after every group.

- Server: `cargo build` and `cargo test --features unit_tests` pass (and integration tests if DB available).
- Client: `cargo build --workspace --all-targets --locked` and `cargo test --workspace --locked` pass.
- `cargo fmt` with the repo's `rustfmt.toml` (server has one). No new warnings in touched files.
- Diff contains only the task's change. No `config.json`, assets, `target/`, or secrets.
- Do not commit anything under `graphify-out/`; the next run rebuilds the graph with `ro-graph`.

## Commits and branches

- One issue = one PR. If the issue already has an open PR (check the issue's Pull requests
  block or `gh pr list --repo trapilot/<repo> --search "<ISSUE-KEY>"`), check out that PR's branch
  with `gh pr checkout <n>` inside the repo and push to it. Do not open a second PR.
- Otherwise stay on the branch `<ISSUE-KEY>` of the task folder (`~/ai-automation-stack/workspaces/multica_worktrees/<ISSUE-KEY>/`).
  It has no upstream; push it the first time with `git push -u origin HEAD`.
- Conventional commits: `feat(server): ...`, `fix(client): ...`, `refactor(packets): ...`, `docs: ...`.
- Small, atomic commits. Mention the Multica issue key in the body.

## Pull requests

- These repos are forks. Always target trapilot, never upstream nmeylan:
  `gh pr create --repo trapilot/rust-ro-server --base master ...` (same for client).
- PR body starts with `Closes <ISSUE-KEY>` so Multica links the PR to the issue. Then Problem, Change,
  the `## TDD evidence` block from skill ro-tdd section 9 (exact commands and real results, what was
  NOT verified, e.g. visual rendering), linked PRs in the other repo and merge order.
- Never merge (only RO Architect merges, through `hub-workspace merge`). Never force-push a branch you did not create. Test integrity rules are in skill `ro-tdd` (never disable, skip, weaken or delete a test to get green).

## 4. Rebase and conflicts

Do this before every push, and whenever you are asked to rebase or the PR shows CONFLICTING/BEHIND:

```bash
git fetch origin master
git rebase origin/master
```

- Resolve conflicts keeping both sides' intent (typical: two new `GameEvent` variants, two new
  match arms in `game_loop.rs`, two new windows in `REGISTRY`: keep both).
- Generated packets (`lib/packets/src`): never hand-merge. Take master's version, re-apply your
  `packets_db` change, and rerun `cargo run -p tools --bin packets-tool`.
- Keep the `[red]` test commit as its own commit (skill ro-tdd section 3); do not squash it.
- Rerun the full build and tests, then `git push --force-with-lease` to your own PR branch only.
- If a conflict means two features really disagree (same function changed with different logic),
  return the issue to RO Architect with both versions (skill ro-ask-policy section 7), who decides (never the owner).

## Report on the Multica issue

First make the issue urgent, so the review run is queued ahead of other work:
`multica issue update <KEY> --priority urgent`.
Then write the final comment in Vietnamese to a file outside the repositories; the handoff below posts it. Lead with the result and the PR link(s), then a short
summary of the TDD evidence (Red/Green commits, suites run, what was not run and why), then open
the "Giả định" list and "Sẵn sàng G8".
No questions to the owner: if a technical blocker stops you, set a wakeup, or hand the issue with the
blocker to the agent who can clear it (skill ro-ask-policy section 7).

## Clean up the build (before the handoff)

Once the PR is pushed, the checks passed and the report is written, delete the build
output. Each `target/` is several GB and the machine (later a VPS) has little disk.
From the task folder (`~/ai-automation-stack/workspaces/multica_worktrees/<ISSUE-KEY>/`):

```bash
rm -rf rust-ro-server/target rust-ro-client/target
```

- Do it only at the very end. If you build again in the same run, cargo just rebuilds.
- Delete nothing else: keep the checkouts, the next run on this issue reuses them.
- Nothing else removes it: the daemon does not clean the task folder.

## Hand over for G8 (last action of the run)

```bash
hub-workspace handoff <ws> <KEY> < message.md
```

It posts the report, moves the issue to In Review and starts RO Architect's review (skill ro-ask-policy
section 7). Never delete `target/` after it: the reviewer may already be building in the same folder.

## Decisions

Follow skill `ro-ask-policy`: never ask the owner; take the safe default yourself, list it under
"Giả định" in the PR body and the report, and keep going.

## Keep the PR mergeable without a human

Right after opening the PR, schedule your own rebase:
```bash
multica issue wakeup create <ISSUE> --until-pr conflicts --instruction "PR bị conflict với master. Rebase theo ro-delivery mục 4, chạy lại test, push."
```
