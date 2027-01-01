---
name: ro-collision-control
description: Detect and prevent merge conflicts between parallel agent tasks on the RO repos - collision check before dispatch, rebase routing after a merge, and freeing tasks that are stuck or wait for each other. Use as RO Architect when dispatching work or when the merge-watch autopilot runs.
config:
  scope: workspace
  tags:
    - ro
    - collision
    - merge
---

Every issue gets its own folder and branch, so agents on different issues never clash while working.
Agents on the same issue share that folder and work one after another.
Conflicts appear only at merge time, when two PRs touch the same lines.

## Hot-spot files (almost every feature touches them)

| Repo | Files |
|---|---|
| server | `server/src/server/model/events/game_event.rs`, `server/src/server/game_loop.rs`, `server/src/server/request_handler/mod.rs`, `server/src/server/model/events/client_notification.rs` |
| server (generated) | `tools/packets/packets_db`, `lib/packets/src/**` |
| client | `client/src/events/mod.rs`, `client/src/ui/windows.rs`, `client/src/main.rs` (`handle_ui_events`), `lib/network/src/handler.rs`, `lib/game/src/event.rs` |

## Before dispatch

1. Write the expected file list on the issue.
2. Collect what is in flight:
   ```bash
   multica issue list --status in_progress --output json
   multica issue list --status in_review --output json
   gh pr list --repo trapilot/rust-ro-server --state open --json number,title,headRefName,files
   gh pr list --repo trapilot/rust-ro-client --state open --json number,title,headRefName,files
   ```
3. Decide:
   - No shared file: dispatch now, in parallel.
   - Shared only append-style hot spots (a new enum variant, a new match arm): dispatch now, note "có thể phải rebase sau  ROG-xx" on the issue. Rebases of this kind are cheap.
   - Same function, same packet, or `packets_db` both sides: serialize. Comment "Chờ ROG-xx merge rồi mới làm", leave the issue in Todo, and add an issue wakeup on it.
4. Packet work never runs in parallel with other packet work.

## After a merge (merge-watch autopilot)

1. For each repo: `gh pr list --repo trapilot/<repo> --state open --json number,headRefName,body,mergeable,mergeStateStatus`. GitHub computes `mergeable` lazily; if it is UNKNOWN, wait ~30 s and query again (at most 3 times).
2. For each PR that is CONFLICTING or BEHIND:
   - Find its Multica issue: the `Closes <KEY>` line in the body, or the branch/title.
   - Find the owning agent: the agent that opened the PR (the branch is the issue key; see the issue's runs or the PR comments).
   - Comment on that issue, mentioning the agent with the exact markdown from `multica agent list` (`[@RO Coder](mention://agent/<agent-id>)`): "PR #<n> bị conflict/behind sau khi merge #<m>. Rebase lên master theo `ro-delivery` mục 4."
   - Do not mention the same agent twice for the same PR within 2 hours.
3. Wake up issues that were waiting on the merged PR and dispatch them.
4. Run the "Stuck check" below.
5. If nothing needs action, finish silently (no comment).

## Stuck check (no task waits forever)

Run it after every merge, and before you make any issue wait.

1. **Merged but not done.** For each issue in review, list its PRs (`Closes <KEY>`) in both repos with `gh pr list --repo trapilot/<repo> --state all --limit 100 --json number,state,title,body`. At least one merged and none open: run `hub-workspace merge <merged pr> --issue <KEY>`. On a merged PR it only moves the issue to done. A parent in review whose sub-issues are all done or cancelled, with no open PR of its own: `multica issue status <KEY> done`.
2. **Waiting for each other.** Run `hub-workspace waits <issue>`: it follows every wakeup, blocked-by and sub-issue link and prints each `LOOP`. Do not work the chain out by hand. (The bridge also breaks a loop that stays quiet for 10 minutes; when its comment says your issue goes first, hand it over at once.) Break a loop now: pick one issue to go first (server PR before client PR, then an approved PR, then the lowest issue number), comment "Đi trước: gỡ chờ vòng <KEY> ↔ <KEY>", and let it rebase and merge. The others go one at a time in the same order, each rebasing after the merge before it.
3. **Waiting for nothing.** The issue it waits for is done or cancelled, or the PR is merged or closed: resume the waiting issue now.

1. **Merged but not done.** For each issue in `review`, list its related PRs across the workspace repositories with `gh pr list --repo trapilot/<repo> --state all --limit 100 --json number,state,title,body`. If at least one PR is merged and none are open: run `hub-workspace merge <workspace> <ISSUE-KEY>` (or pass `--squash` / `--rebase` / `--merge` as needed) to update the repo and refresh the graph, then move the issue to `done`. For a parent issue in `review` whose sub-issues are all `done` or `cancelled` and which has no open PR of its own: update the issue status to `done`.
2. **Waiting for each other / blocked or pending.** Run `hub-workspace waits <workspace> [pr_number_or_branch]` to check open PR status (`number`, `title`, `headRefName`, `isDraft`, `mergeable`, `reviewDecision`) across each repository in the workspace. Once you determine which PR/issue should go first (prefer server PR before client PR, then an approved PR, then the lowest issue number), note the order clearly and rebase/merge them one at a time after the preceding PR merges.
3. **Waiting for nothing.** When the target it waits for is `done` or `cancelled`, or the related PR is `merged` or `closed` (and no blocking status such as draft, conflict, or pending review remains), resume or merge the waiting issue right away.

Rules that prevent it:
- A conflict is never a reason to wait. The owning agent rebases on current master at once; only the merges are one at a time.
- Before "Chờ <KEY>", run `hub-workspace waits <issue>`. Exit 5: KEY already waits for this issue, directly or through others, so this issue goes first.
- Every wait names one KEY and has a wakeup with `--expires-in` and `--on-timeout wake`. When it times out, run this check again; do not just wait again.
