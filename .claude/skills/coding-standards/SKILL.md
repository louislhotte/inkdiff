---
name: coding-standards
description: inkdiff coding standards, based on Andrej Karpathy's guidance for working with code - think before coding, simplicity first, surgical changes, and tests that prove the change. Use before writing, modifying, or reviewing any code in this repo, when planning a change, and before committing or opening a PR.
---

# Coding standards

These bias toward caution over speed. For a typo or a one-line fix, use judgment;
for anything else, all four sections apply.

## 1. Think before coding

Do not assume. Do not hide confusion. Surface tradeoffs.

- State your assumptions explicitly. If one is uncertain and cheap to check, check it; otherwise ask.
- If the request has more than one reasonable reading, present them. Do not pick silently.
- If a simpler approach exists than the one asked for, say so before building.
- If something is unclear, stop and name what is unclear. Guessing produces code that looks right and is not.

## 2. Simplicity first

Write the minimum code that solves the problem. Nothing speculative.

- No features beyond what was asked.
- No abstraction for code with a single caller. No traits, generics, or config knobs "for later".
- No error handling for states that cannot happen. Handle real failure modes properly instead.
- No new dependency when the standard library or a few lines will do. Each crate costs WASM size and build time.
- If you wrote 200 lines and 50 would do, rewrite it.

Test: would a senior engineer call this overcomplicated? If yes, simplify.

## 3. Surgical changes

Touch only what the task requires. Clean up only your own mess.

- Do not "improve" adjacent code, comments, or formatting. Do not refactor what is not broken.
- Match the existing style, even where you would have chosen differently.
- Unrelated dead code or bugs you notice: mention them, do not fix them in this change.
- Remove imports, variables, and functions that your change orphaned. Leave pre-existing dead code alone.

Test: every changed line traces directly to the request.

For PRs this means:

- One logical change per PR. A refactor and a behavior change are two PRs; land the refactor first.
- Aim for under ~400 changed lines. The pre-commit hook warns past that; treat the warning as a question, not noise.
- The description says what changed, why, and how it was verified. A reviewer should not have to reverse-engineer intent from the diff.

## 4. Tests back every change

Turn the task into a check that can fail, then loop until it passes.

| Task | Becomes |
|---|---|
| Fix a bug | Write a test that reproduces it, watch it fail, then make it pass |
| Add a feature | Write tests for the behavior, including empty and boundary input, then make them pass |
| Refactor | Tests pass before and after, with the tests themselves unchanged |

- A behavior change without a test is not done. If it cannot be tested, say why in the PR.
- Watch the new test fail before the fix. A test that has never failed proves nothing.
- Test behavior through the public API, not implementation details, so refactors do not break tests.
- Never weaken, skip, or delete a failing test to get green. If the test is wrong, fix it and explain.
- For multi-step work, write the plan as steps with a check each (`1. step -> verify: check`) before starting.
- Report what you ran and what happened. "Should work" is not verification.

## Mechanics in this repo

- Hooks live in `.githooks/`. Enable once per clone: `git config core.hooksPath .githooks`.
- `pre-commit` checks staged changes for whitespace errors, conflict markers, secrets, and files over 1 MB,
  then runs `cargo fmt --check`, `cargo clippy -D warnings`, and `cargo test` when Rust files are staged.
- `commit-msg` enforces Conventional Commits with a subject of 72 characters or fewer.
- Do not use `--no-verify` to get past a failing check. Fix the cause. If you truly must bypass, say so in the PR.

## Changing the search or the cleanup

A change to `src/myers.rs`, `src/tokens.rs`, `src/cleanup.rs` or the fallbacks in `src/diff.rs` can alter
every diff the library returns. Tests passing is not enough to know what it did.

- Run `cargo bench --bench corpus` and `cargo bench --bench corpus -- holdout` before and after, and
  compare edit bytes and edits, not only speed. Fetch the corpora once with `benches/corpus/fetch.sh` and
  `benches/corpus/fetch.sh holdout`. If the output changes, say so in the PR and say why it is better.
- Nothing may be tuned on the held-out corpus. It is there to check choices made on the first one.
- Run `cargo bench --bench short` when the change touches what every call does.
- Try inputs the corpora do not have: two unrelated texts, a table with one value changed on every row at
  several sizes, a large text with small changes all over it. That is where the real problems were found.
- `diff_minimal()` must stay exactly minimal. `diff()` may give that up for bounded time, and only that.
- Quote figures from the output of a run. Throughput moves by about 10% between runs: do not report a
  difference of that size as a gain.

## Before you commit

1. Does every changed line trace to the request?
2. Is there a test that fails without this change and passes with it?
3. Did you run the tests and read the output?
4. Could it be smaller?
