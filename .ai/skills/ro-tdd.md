---
name: ro-tdd
description: The single TDD and quality policy for every RO agent - risk tiers, test-first with a batched Red and grouped Green cycles (separate cycles for critical invariants), test ownership, quality gates G1-G8, test integrity, flaky tests, and the TDD evidence block for the PR. Use on every task that changes behavior, tests, packets or data in rust-ro-server or rust-ro-client.
visibility: workspace
visible-to:
  - workspace-members
config:
  scope: workspace
  tags:
    - ro
    - tdd
    - testing
    - gates
---

This skill is the only place testing rules are defined. Agent instructions and other skills point
here and add their own scope. They never restate, relax or override these rules. To change a rule,
propose it in a comment to RO Architect; a human edits this file.

## 1. Principles

1. **Requirement first.** Every behavior change has acceptance criteria written as checkable
   behavior (Given / When / Then), including edge and failure cases. Ambiguous: RO Architect decides the most reasonable reading per skill ro-ask-policy and writes it as "Giả định"; never leave it implicit.
2. **Test first.** Write the test from the acceptance criteria, not from the code you plan to write.
3. **Red, Green, Refactor**, each step observed by running it (section 3). Coverage is per scenario;
   the implement-and-verify cycle is per functional group.
4. **Regression.** Every bug fix ships a test that reproduces the reported failure on the old code.
5. **Integrity.** Never delete, `#[ignore]`, loosen an assertion or change an expected value to get
   green. Allowed only when the requirement changed, and the PR names that requirement.
6. **Determinism.** No network, wall clock, unseeded randomness or order dependence between tests.
   Inject time and RNG. A real DB only in integration tests (testcontainers).
7. **Self-verification.** Passing tests are not acceptance. There is no QA agent: the implementer runs the
   section 7 self-check before delivering, and human testers do end-to-end acceptance after the PR.
8. **Contracts.** Wire protocol changes are designed by RO Architect and implemented by RO Coder, with contract tests.
9. **Risk-based depth** (section 2). No test-count or coverage targets. Safety for concurrency,
   ownership and ordering is never traded for tokens.
10. **Evidence.** Report only commands you actually ran, with their real output. Not run means you
    write "not run" and why.

## 2. Risk tiers

RO Architect writes `Risk: T0|T1|T1-C|T2` in every issue next to `Files:`. Missing line means T1.
Legacy labels: old T3 = T0; old T2 = T1; old T1 = T1, or T1-C when it is concurrency/ownership/ordering.

| Tier | Typical work | Cycle |
|---|---|---|
| **T0 low** | refactor without behavior change, docs, config JSON data, regenerated packets only, build/CI/infra, small isolated logic | Write the tests and the implementation, run the related tests. No Red commit. |
| **T1 medium/high** | gameplay logic and services, client state and UI, file formats, projection math, combat formulas, persistence, packets, every bug fix | Batched Red (all matrix tests at once), then Green per functional group. |
| **T1-C critical concurrency** | game-loop / thread interaction, races, item/zeny ownership, ordering of events, anything with `unsafe` shared state | As T1, plus every critical invariant (race, ownership, ordering) has its own Red commit and its own Green commit, and the final checkpoint includes the stress run. |
| **T2 critical architecture** | cross-cutting redesign, new threading model, schema or protocol redesign | As T1-C, plus RO Architect does an independent verification and a deep review before G8 (section 5). |

A bug fix is at least T1: its test must be seen failing on the old code.

## 3. Red, Green, Refactor (grouped)

RO Architect's spec carries a **test matrix**: one row per scenario with ID, functional group, Given/When/Then,
test name, level (unit / integration / stress) and an `invariant` mark for T1-C/T2 critical invariants.

1. **Write all the matrix tests first** (T1 and above), plus the minimum stubs to compile
   (`todo!()` or a default return, no logic). Compile once and run the new tests with one filter
   (`cargo test -p <crate> <module_or_prefix>`, server: `--features unit_tests`). Every new test must
   fail for its expected reason; a compile error, a missing DB or an unrelated failure is not Red.
   Commit `test(<scope>): <feature> [red]`. For T1-C/T2, each `invariant` row gets its own Red commit
   instead (one test, one commit), so its failure is attributable.
2. **Save the Red evidence** right then: the Red SHA(s) and one failure line per test (assertion or
   `todo!()` message). This saved log is the proof. Nobody re-runs Red commits later (not the
   implementer, not RO Architect), as long as the SHA and log are in the evidence block.
3. **Green per functional group:** implement one group, then run only that group's tests plus the
   regression tests of the modules you touched (narrow filter, never the full suite here). Commit
   `feat|fix(<scope>): <group>`. For `invariant` rows: one Green commit per invariant, touching only
   what that invariant needs. Do not edit Red tests here; if one was wrong, fix it in its own
   `test(...)` commit that says why.
4. **Refactor commit(s)**, optional: tests unchanged and still green (narrow run).
5. **Final checkpoint, once:** full unit suite, integration suite (when persistence, DB, the game loop or
   cross-thread state is touched, or the tier is T1-C/T2), client build when server `lib/packets`,
   `lib/models` or `lib/movement` changed, and for T1-C/T2 the **stress run**: the invariant and
   concurrency tests repeated 20 times in one compiled binary
   (`for i in $(seq 20); do cargo test ... <filter> -q -- --test-threads=8 || break; done`) plus any
   dedicated stress test in the matrix. Re-run the checkpoint only if you rebase onto a changed master.

- Done only when every matrix row is a passing test. A row you could not turn into a test is reported
  under "Not verified" with the reason; never silently dropped.
- Never write production code for a group before its tests exist and were seen Red.
- Keep the Red commit(s) as their own commits through rebases. Never squash them into the fix.
- **Token hygiene:** never let full cargo output into the context. Use `-q`, and pipe through
  `2>&1 | grep -E "^test |panicked|error(\[|:)|test result|FAILED" | tail -n 60`. Read more only to
  debug a failure you cannot explain.

## 4. Test ownership

| Tests | Where | Writes | Checked by |
|---|---|---|---|
| Server unit | `server/src/tests`, `cargo test --features unit_tests` | RO Coder (self-check) | human testers (end to end) |
| Server integration (DB) | `cargo test --features integration_tests` (needs Docker) | RO Coder (self-check) | human testers (end to end) |
| Contract (packets) | server `lib/packets` tests; client `lib/network` handler tests | RO Coder (self-check) | human testers (end to end) |
| Client logic and UI | `lib/game`, `lib/ui-*`, `client/src` (GPU-free, `lib/ui-core/src/test_support.rs`) | RO Coder (self-check) | human testers (end to end) |
| Formats and render math | `lib/formats/tests`, CPU tests in `lib/renderer`, `lib/effects` | RO Coder (self-check) | human testers (end to end) |
| Config data loads | server test that loads `config/*.json` | RO Coder (self-check) | human testers (end to end) |
| Cross-repo flow (packet, handler, GameEvent) | both repos | RO Coder (both sides, one run) | human testers (end to end) |
| Acceptance scenarios (all tiers) | spec on the issue, then tests in the PR | RO Architect designs, RO Coder codes | RO Architect (G8) |
| Visual output | none: no GPU on the runtime | listed under "Not verified" | human owner |

- Anyone may add tests to another agent's suite inside their own PR.
- Nobody weakens another agent's test to fix a failure. If you think it is wrong, @mention its owner
  or RO Architect with the reason and stop that part.

## 5. Quality gates

| Gate | Who | Passes when |
|---|---|---|
| G1 Requirement | RO Architect | acceptance criteria are testable; `Risk:` set |
| G2 Test design | RO Architect (spec with test matrix) | rows cover happy path, edge, negative, failure; groups and `invariant` marks set |
| G3 Red | implementer | batched Red (and per-invariant Reds) observed failing for the expected reason; SHA + log saved |
| G4 Green | implementer | each group's tests and related regression pass |
| G5 Checkpoint | implementer | full suites once at the end (plus stress for T1-C/T2); client build too when server `lib/packets`, `lib/models` or `lib/movement` changed |
| G6 Engineering | implementer | `cargo fmt`, build, no new warnings in touched files, no secrets, assets or `config.json` |
| G7 Self-check | implementer | section 7 checklist run and reported in the evidence block. T2 adds RO Architect's independent verification: re-run the invariant and stress tests at the PR head (one build) and review the full diff for races, ownership and ordering |
| G8 Acceptance | RO Architect | every issue has the evidence block, every spec scenario maps to a test, the self-check is reported, then RO Architect posts `RO-ARCHITECT: APPROVE <head sha>` on the PR, the criteria are covered, risks listed. Then `ro-merge` merges if the owner enabled auto-merge; otherwise the human merges |

- T0 skips G3. Docs-only work skips G3 to G5.
- G8 reads the saved evidence; it does not rebuild or re-run Red, except the T2 verification above.
- End-to-end and acceptance testing is done by human testers, from the "Cần kiểm thử thủ công" list
  in RO Architect's report.
- Infrastructure failure (no Docker, OOM, timeout, network) is reported as such, never as a pass or a
  code failure. T2: note "not run: <reason>" and continue. T1-C/T2, or T1 with DB behavior: issue -> blocked.
- These gates live inside the existing board flow. Board statuses do not change.

## 6. Adaptations

- **Refactor:** if the touched behavior has no test, add a characterization test first (it passes on
  the old code), then refactor.
- **Regenerated packets:** generated code is not hand-tested; contract tests cover the packets changed.
- **Config JSON data:** valid JSON, the server config-load test, `unit_tests`. Balance values are not
  asserted, only that they load.
- **Docs:** no test gates.
- **Spike:** marked `Spike` in the issue; findings only, not merged as production code. Follow-up
  implementation is a new T1 or higher issue.
- **Rendering:** test math, parsing and state on the CPU; list visual checks for the human.

## 7. Self-check (G7, implementer, before delivering)

1. **Red evidence** is in the block: SHA(s) and one real failure line per test (no re-run needed).
2. Each matrix row maps to a test that would fail if the behavior broke (list the mapping).
3. **False positives:** assertions that cannot fail, asserting the mock's own return, comparing a
   value with itself, only `is_ok()` where the value matters, tests that never call the changed code,
   swallowed panics, `#[should_panic]` without `expected`, new `#[ignore]`.
4. **Mocking** only at boundaries (DB, network, time), never the unit under test.
5. Edge, negative and failure cases present for the tier.
6. **Test diff:** any deleted or weakened assertion or changed expected value is justified by a requirement change.
7. **Determinism:** T1-C/T2: the stress run passed 20/20. Others: no clock, RNG or order dependence by construction.
8. Add tests for the riskiest path beyond the matrix (bad input, boundaries, ordering).

Do not deliver while 1, 2, 3, 6 or 7 fails; fix it first.

## 8. Flaky tests

- Flaky means it both passes and fails on the same commit. "Rerun until green" is never evidence.
- Check it on master. If it fails there too, it is not your change: report it to RO Architect, who opens
  an issue for the suite owner (section 4).
- Quarantine only with `#[ignore = "flaky: <ISSUE-KEY>"]`, approved by RO Architect on that issue, with an
  owner and a fix plan. Never to unblock a PR that touches the same code.

## 9. TDD evidence block

Put this in the PR body (skill ro-delivery) and summarize it in the issue report. Paste real output
lines only.

```
## TDD evidence
Risk: T1-C
Red (batched): <sha> `cargo test --features unit_tests pickup_` -> 9 failed: S1 todo!(), S2 left 0 right 1, ...
Red (invariants): S6 <sha> stale view read; S10 <sha> access off loop thread did not panic
Green: group A <sha>, group B <sha>, S6 <sha>, S10 <sha> (each: group tests + related regression ok)
Refactor: <sha> | none
Matrix: S1 -> test_a, S2 -> test_b, ... (all covered | uncovered: <n: reason>)
Checkpoint: unit ok (N passed); integration ok | not run: <reason>; stress 20/20 ok | n/a; client build ok | not needed
Self-check: no weakened assertions, mocks at boundaries only
fmt / warnings: ok
Skipped or ignored tests: none | <test: reason, issue>
Not verified: <visual output, live DB, ...>
Next: RO Architect G8, then human testers
```

## 10. Never

- Claim a test passed without running it, or paste output you did not get.
- Delete, ignore or weaken a test, or change expected behavior to match the implementation.
- Squash a Red commit into the fix.
- Merge an invariant's Red or Green into a batch: T1-C/T2 invariants keep their own commits.
- Write tests that need network, the real clock, unseeded randomness or a fixed test order.
- Rely only on snapshot tests for UI or render logic.
- Report an infrastructure failure as a code failure or as a pass.
