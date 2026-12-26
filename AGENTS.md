# Quench: Typed Reactive Partial Evaluator

GOAL: Build Quench from fractal, typed blocks that can be fully trusted. Facts travel with values: never lost, never guarded, never checked twice.

## Terms
- QC (QuenchCode): statically typed, pure, functional Lisp dialect. The language everything is defined in.
- QX = P3: optimizes SYSTEM programs. Runs the Futamura blocks (meta-optimizers, meta-specializers), produces fusions, supersets, kernels, stencils. Builds the Quench binary and controls everything in it.
- Quench = P1-P2: optimizes USER programs at runtime.
- Printer: turns a finished program into machine code. It decides nothing: every fact it uses comes with the program.
- Memory management: written in QC, responsible for its full cycle and efficiency.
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
- Remove all glue and mismatches between QC, the printer, memory management and the machine (execution models, APIs).
- Analyze QC's implementation and usage, then optimize, reduce, simplify and unify both.
- Enforce Law 2 by design.

Done when: `qx check pure-laws`, `jones-lua` and `jones-js` pass with zero open steps, and `qx show zero` reports 0 untyped or impure places.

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
- QC owns the full cycle of memory management and its efficiency.
- Printer x GC is valid by definition, proven.

Done when: no Rust exists outside the seed, and the printer x GC proof passes.

## Checks and pushes

- No GitHub CI: no workflow files on any branch. The checks are in push.sh and qx.
- Nothing lasts longer than 60 seconds: no build, check, push or single job. What reaches the limit is a fault and gets repaired.
- Everything lands on v2-experimental through push.sh. No direct git push to that branch, merges included.
- Push to `v2-experimental` only with `bash push.sh` from your worktree, with everything committed. Never `git push` it by hand.
- Wrong results block a push: before the join, push.sh runs every program of `tests/` that judges itself on the binary of your commit, with and without the JIT (`tests/results.sh`). Only the programs that a change reaches run again. Build with `qx build-dev` while you work, then this takes seconds. A tree without `tests/node` cannot push a change of the product.
- push.sh joins the tip and waits only for what ends within 60 seconds together: the build, `qx show zero` (types, purity and slow forms of all sources) and `qx check copies` (nothing written twice, no parameter that lost its type). It refuses a limit that rose. If the tip moved meanwhile, it joins again. A join with conflicts stops: merge the tip by hand, commit, and start push.sh again.
- After the push it runs one round of at most 60 seconds with all other rows (`ROWS` in `qc/qx/check/50-test262.qc`) on the pushed tree: the rows without a passed result on these inputs, those tried longest ago first. A row that the end of the round stops goes on in the next round from the results it has kept. `bash push.sh round [ROW...]` starts a round by hand.
- A row that had the whole round and did not finish is `too-slow`, which is a failure: the round names the jobs it was in. A job inside a check is stopped after 60 seconds and fails.
- Every push names the rows that failed or were too slow last, since which commit, and who is on them. Whoever pushed the commit repairs the row at once. Take a red row before you repair it: `bash push.sh repairing ROW WHO`; a row that passes is free again.
- The purity rows of `pure-laws` (`open-lua`, `open-js`, `open-qc`, `open-tagged`, `open-linked`) expect zero open steps and stay failed until they reach it.
- Limits in `qc/qx/quench-limits.qc` only go down. A round that measured a lower count pushes it, and push.sh refuses a limit that rose. A join keeps the tip's limits, because the joined code may not reach a count that one side measured alone. Never raise one, and never add a margin, a skip list or a flag: fix the cause.
- qx refuses untyped or impure QC on every command (file:line and cause). Fix the place; there is no switch.
- QC has one printed form: `qx lint` checks it and the standard in `qc/kernel/LAWS.md` (under a second), `qx lint fix` prints it. push.sh prints your files before it joins.
- A branch that does not hold commit 3a453293d5 yet: `git merge 3a453293d5 && cargo build --release && bash push.sh`. Never `git merge` or `git pull` v2-experimental into such a branch: every file was printed after that commit, so all of them would conflict. push.sh prints both sides first.
- After a merge that touches `src/`, run `cargo build --release` before running qx.
- A change of `ops.qc` or `layout.qc` needs no seed: the tools of the last language make the new ones, in under 15 seconds. The seed (over a minute) runs only in a tree without tools: copy `target/release/qx-by/` from another tree instead.
- quench.run is served from `docs/` on `v2-merged`. Each branch edits its own `docs/`; nothing copies one to another.
