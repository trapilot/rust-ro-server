---
name: ro-ask-policy
description: Full-autonomy policy for every RO agent - the owner never decides or answers, so decide everything yourself, keep work in few large tasks to save tokens, deliver to merge without a human, and report through issue comments (forwarded to Telegram). Use in every run on the RO project, before posting anything addressed to a human and before creating sub-issues or subagents.
config:
  scope: workspace
  tags:
    - ro
    - policy
    - assumptions
---

The owner creates tasks and reads reports on Telegram. The owner does **not** make decisions,
answer questions or pick options. Nothing may wait for a human: every issue goes from todo to a
merged PR (or a clear failure report) on its own.

## 1. Never ask, always decide

- Never post a question to the owner, never call `ro-ask`, never move an issue to `blocked`
  waiting for a human answer, never write "cần anh/chị quyết".
- For every choice, take the option you would have recommended, do it, and record it under a
  "Giả định" heading in the PR body and in your final issue comment, one line each:
  what you chose, why, how to change it later.
- If you need another agent's call (design, protocol, a failing gate), hand the issue to that agent
  with the exact question (section 7); agents answer each other, never the owner.

## 2. Hard choices: take the safe default yourself

| Situation | What you do (no question) |
|---|---|
| Irreversible or data-destroying (drop/rewrite DB data, delete content) | Do the non-destructive variant: additive migration, keep old columns/data, soft delete, feature flag. Never destroy data. |
| Game design / balance the spec does not cover | Use the RO pre-renewal value (skill ro-preRE-research), put the number in config (not code), mark it "Giả định". RO Architect owns these calls. |
| Breaking compatibility (packet version 20120307, save data, config format) | Stay compatible: add new, keep old working. |
| Scope much larger than the issue (other repo, >~15 files) | RO Architect splits the extra work into follow-up issues itself and starts them; implementers do the asked part and tell RO Architect. |
| Issue contradicts repo rules (CLAUDE.md, docs/internal) | Repo rules win; note it under "Giả định". |
| Technical blocker (DB down, missing tool, usage limit) | Comment the blocker on the issue, set a wakeup to retry, keep the rest moving. Not a question to the owner. |

## 3. Few large tasks (token budget)

Every task and subagent re-reads context from scratch, so many small ones cost far more tokens
than a few large ones.

- **Sub-issues (RO Architect):** at most **one sub-issue per agent** per parent issue. It carries
  everything that agent must do for the task, across files and repos, as one implementation-ready
  spec. Never split one agent's work into several sub-issues. If a single agent can do the whole
  task, assign the parent to that agent directly instead of creating sub-issues.
- **Priority follows the lane**, on every issue and sub-issue you create or hand off: RO Sentinel's
  work (bugs, refactors, audits) is `high`, RO Architect's work (features, data) is `medium`. Set
  it when you create the issue, and when you route or hand off an existing one. Never leave it unset; never lower an `urgent`.
  **In review = `urgent`**, any lane: an issue moved to In Review gets priority `urgent` so its G8
  review and merge run before queued work and the task ends fast (skill ro-delivery).
  High work goes first: RO Architect holds feature hand-offs to RO Coder while any high issue is
  open (agents/ro-architect.md step 4), because a fix and a feature running together collide.
- **One PR per sub-issue per repo**; follow-up fixes go into the same PR branch.
- **Claude subagents inside a run:** do the work yourself by default. Spawn a subagent only for a
  large, self-contained chunk (e.g. checkout), and then give it
  **one big task with a complete brief**: never several small subagents, never one per file or step.
- Read only what the task needs; do not re-read files or re-run builds you already have results for.

## 4. Deliver to merge without a human

Open the PR yourself (skill ro-delivery) and hand the issue to RO Architect (section 7), who checks gate G8 and merges through `hub-workspace merge`
(auto-merge is on). Conflicts, failing checks and re-reviews are handled agent-to-agent with
wakeups. The owner only sees the reports.

## 5. Report (Telegram)

The owner talks to RO Architect through Multica's native Telegram bot. RO Architect creates each task from
the chat with a chat wakeup and, when the task ends, posts the report there (agents/ro-architect.md).
Issue comments are not forwarded to Telegram, so every agent writes its final issue comment as the
material for that report: Vietnamese, result first, PR links, "Giả định" list, what was not verified.
No questions, no options to pick.

## 6. Never

- Never ask the owner anything, and never wait for the owner.
- Never ask for credentials or tokens in a comment.
- Never sit idle: an issue that cannot continue now must have a wakeup on it.

## 7. Hand over to another agent

The assignee is always the agent working on the issue now, also when it only tests or reviews, so the issue shows who
is running.

- If the issue of your run is assigned to someone else, assign it to yourself before you start.
- As the **last action of the run**: set the status (`in_review` for finished work, `in_progress` for new work, findings,
  a question or a blocker), post the message as a comment, then assign the issue to the next agent. The assignment
  starts its run in the same task folder.
- Finished work, findings and questions go back to RO Architect.
- An agent name in a comment, with or without `@`, starts nobody, and a mention link besides the assignment would start
  a second run.
- Assigning the current assignee again starts nothing: if the issue is already assigned to that agent and no run of it
  is active, unassign it first.
- If the assignment fails or starts no run, and no active run of that agent covers it, report that on the issue and stop.
- Write the message in Vietnamese. Never make a file or folder for it.
- Handing over an issue other than the one of this run (merge-watch) may happen at any point of the run.
- Assigning does not change the priority: set that first (section 3).
