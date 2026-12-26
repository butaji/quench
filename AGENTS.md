# Quench: Typed Reactive Partial Evaluator

GOAL: Build Quench from fractal, typed blocks that can be fully trusted. Facts travel with values: never lost, never guarded, never checked twice.

## Terms
- QC (QuenchCode): statically typed, pure, functional Lisp dialect. The language everything is defined in.
- QX = P3: optimizes SYSTEM programs. Runs the Futamura blocks (meta-optimizers, meta-specializers), produces fusions, supersets, kernels, stencils. Builds the Quench binary and controls everything in it.
- Quench = P1-P2: optimizes USER programs at runtime.
- QS: memory management. Responsible for its full cycle and efficiency.
- P1 = mix(interpreter, program). P2 = mix(mix, interpreter). P3 = mix(mix, mix).

## Laws (every stage, every change)
1. Reactive: a fact is proven once. No guards, no re-checks.
2. A value always travels with its facts. QX/QC fails at every execution level on a value without facts, by design.
3. QC cannot express slow or inefficient code, by language design.
4. QX refuses every inefficiency in QC that its analysis can find.
5. Zero glue between blocks and layers. Everything is unified, fractal, recursive, joined by Kleisli composition.
6. Keep the purity of Futamura and Ershov.
7. Less is more: the Quench binary is minimal on all attributes.
8. DRY, SSOT: fix the cause in the foundation, not the symptom.
9. QC never generates Rust.

## How to work
- Luna/Haiku swarms work on the stages in parallel. One agent = one task = one measured result.
- Order tasks by Reach x Impact x Confidence / Effort.
- Loop: measure -> find the root cause -> fix it in the foundation -> prove -> measure again.
- Build from the bottom up, following the big picture.
- Follow [Checks and pushes](#checks-and-pushes) below for checks and pushes.

## Stage 0. Instant development
- Remove all bottlenecks: everything slow becomes instant.
- QX runs as instantly as possible, with every AOT/PE optimization it can make applied to itself.
- QX builds the full-featured Quench binary in the most efficient way possible, so that Quench runs any user program as efficiently as possible.
- QX analyzes JS and Lua user programs, finds where our algorithms turn them into slow code, and we fix those algorithms.

Done when: build, check and analysis are instant, and QX names the cause of any slow code we generate.

## Stage 1. Pure, proven foundation
- Pure P1-P3 and Typed Jones Optimality for JS, Lua and QC, defined in QC.
- All front-end parsing is defined in QC and shares as much as possible.
- Generated compilers are the cheapest and most efficient possible, proven.
- Pure mix, for parallel compilation.
- Rust lives only in QX, metacircular API included, and shrinks to the seed. Rust interop limits us: move as much as possible to QC without losing efficiency.
- Remove all glue and mismatches between QC, QS and the machine (execution models, APIs).
- Analyze QC's implementation and usage, then optimize, reduce, simplify and unify both.
- Enforce Law 2 by design.

Done when: `qx check pure-laws`, `jones-lua`, `jones-js` and `jones-proof` pass with zero open steps, and `qx show zero` reports 0 untyped or impure places.

## Stage 2. Win every benchmark
| Metric  | Lua on AWFY, vs Lua 5.4 and LuaJIT | JS on JetStream, vs Bun, Node and QuickJS |
|---------|------------------------------------|-------------------------------------------|
| Startup | < 0.75x                            | < 0.75x                                   |
| Memory  | < 0.75x                            | < 0.25x                                   |
| Speed   | > 2.0x                             | > 2.0x                                    |

JS speed is compared with Bun and Node only, because QuickJS has no JIT.

- Win one bench at a time, mostly through Futamura primitives. Core fixes are very rare.
- Work on 3 levels:
  1. Algorithm primitives: spot and fix issues as precisely as possible.
  2. Benches: track the comparison.
  3. Global paradigms and principles: push DRY/SSOT and think in foundations.

Done when: each bench meets every target on its own. Averages do not count.

## Stage 3. VM problems impossible by design
- Research all typical problems of JS and dynamic-language VMs: memory leaks, GC overhead and all the others.
- Use the type system to make each one impossible in Quench.

Done when: each problem found has a type or law that rejects it, and a test that shows the rejection.

## Stage 4. Fold the codebase
- Apply the best concepts and principles to reduce LOC: more unified, simpler, more efficient.
- Add or change QC concepts where that helps. QC stays a pure language.

Done when: LOC is down and no check or benchmark got worse.

## Stage 5. Measure every step
- Break all execution flows into exact steps and measure each one. Go deep and gather everything.
- Join the pieces into one big picture and solve it from the foundations, bottom up.
- Cut all waste and seams. Get maximum leverage from Futamura principles and QC's flexibility.

Done when: every step is measured, and is either necessary or gone.

## Stage 6. Optimality built in
- Build P1-P3, Typed Jones Optimality and Generalized Partial Computation into the principles, type system and runtime execution, by design.
- Use QC's types and facts to measure how many static and dynamic (unknown) facts are folded in and produced.

Done when: the types enforce optimality, and every build reports its static and dynamic fact counts.

## Stage 7. Seed-only Rust, proven memory
- Rust is only the seed of QC: it lets QC compile QX/QC. Nothing else.
- QS owns the full cycle of memory management and its efficiency.
- QS x GC is valid by definition, proven.

Done when: no Rust exists outside the seed, and the QS x GC proof passes.

## Checks and pushes

- No GitHub CI: no workflow files on any branch. The check in push.sh is the check.
- Everything lands on v2-experimental through push.sh. No direct git push to that branch, merges included.
- Push to `v2-experimental` only with `bash push.sh` from your worktree, with everything committed. Never `git push` it by hand.
- push.sh merges the tip and runs the push check (`qx check all lua54 laws heap lua-heap wasm wast test262 --list tests/push-262.txt`) on the merged tree. It pushes only on `check: PASS`, and it queues behind other pushers. If the tip moves after the check passed, it joins the new commits, pushes once the joined tree builds and types (`qx show zero`), and then runs the check on the pushed tip. After every push it also runs the groups that the check leaves out: `cleaned-laws` (the generated compilers with their clean-up, which the check itself compares before clean-up), `projection-laws`, `residual-laws`, `jones-js`, `types`, `shape-group` and `law` (smoke tests, start time, sizes). It lists their red laws with the push that showed each one first, and a new one means that `v2-experimental` is broken. `jones-proof` runs nowhere by itself: it needs Lean. A join with conflicts stops: merge the tip by hand, commit, and start push.sh again on that tree. If the tree had passed, its place is held for 15 minutes: pushes that change the same files wait for it, all others go on, and the joined tree runs only the rows that the join changed.
- When push.sh ends with `PUSHED, but the check fails on it`, `v2-experimental` is broken: whoever pushed repairs it at once.
- A speed or size row that is red on the branch is listed with the lowest value measured since it turned red and the push that turned it red. It does not stop a push that measures at or below that value; a push that is worse, a row that is not listed and every other failure stop it. The limit stays, and the row is red until it is back under it.
- A row that is red on the bare tip but not listed came past push.sh. When only such rows stop a push, push.sh measures those parts of the check on the bare tip itself, lists them and applies the rule above; `bash push.sh measure-tip hot-units facts` does the same by hand.
- The purity rows of `pure-laws` (`open-lua`, `open-js`, `open-qc`, `open-tagged`, `open-linked`) expect zero open steps and stay failed until they reach it. They do not stop a push while no count rises above the count in push.sh (`OPEN`) or above the lowest one of a pushed tip. These counts only go down; every other law of `pure-laws` stops a push.
- Take a red row before you repair it: `bash push.sh repairing ROW WHO`. Every push prints the red rows and who is on them; a pushed tip that passes a row unlists it.
- Limits in `qc/qx/quench-limits.qc` only go down. A check that measured a lower count commits it with your push, and push.sh refuses a limit that rose. A join keeps the tip's limits, because the joined code may not reach a count that one side measured alone; the check on the joined tree lowers them. Never raise one, and never add a margin, a skip list or a flag: fix the cause.
- qx refuses untyped or impure QC on every command (file:line and cause). Fix the place; there is no switch.
- After a merge that touches `src/`, run `cargo build --release` before running qx.
- A cut-off push.sh (for example a 10-minute command limit) keeps its place in the queue: start it again on the same tree. Better still, run it in the background.
- `bash push.sh help` in a container that has cores to spare runs slow rows of other pushes: only the rows named in push.sh, on the offered commit, which it fetches and builds itself. It gives its rows back when its own container measures, and ends when its process is stopped. A row whose helper fails or falls silent runs at home.
- Publish quench.run only with `target/node blog/post.mjs publish` (`target/node` is a link to `quench`). `docs/` holds no posts, so a copy of it to `v2-merged` by hand would take the blog down.
