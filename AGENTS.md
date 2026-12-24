# Quench: Typed Reactive Partial Evaluator

**Reactive** means never guarded: facts are never checked twice. The building blocks are fractal and typed, so facts can be trusted, travel with their values and are never lost.

This file is the goal, the plan and the rules. Swarms of small models (Luna, Haiku) work on the stages in parallel.

## Who does what

- **qx is P3.** It optimizes system programs: the Futamura blocks (meta-optimizers, meta-specializers) and the fusions, supersets, kernels and stencils made from them. It produces the full-featured `quench` binary with every AOT and partial evaluation optimization it can make, as close to instantly as possible.
- **quench is P1 and P2.** It optimizes user programs while they run.
- qx controls everything about the `quench` binary, so that binary must be "less is more" on every attribute.

## Stage 0: development is instant

Remove every bottleneck. Everything slow must become instant.

- QC allows nothing slow or inefficient, by its language design.
- qx refuses everything slow or inefficient in QC that its analysis can find.
- qx can analyze JS and Lua user programs, find where our algorithms turn them into slow code, and that is then fixed in the algorithms.

## Stage 1: deliver and verify

- All Rust is only in qx, the metacircular API included.
- Rust holds only the seed. No other Rust: Rust interop limits us.
- P1 to P3 are pure and typed Jones optimality holds, for JS, Lua and QC. Both are defined in QC, a typed pure functional Lisp dialect.
- All front-end parsing is defined in QC, and the front-ends share as much as possible.
- The compilers we generate are the cheapest and most efficient possible, and that is proven.
- Zero glue between blocks and layers. Everything is unified.
- Composition is Kleisli composition, fractal and recursive.
- `mix` is pure, so compilation can run in parallel.
- No glue and no mismatch between the execution models and APIs of QC, Rust, Cranelift and LLVM.
- QC itself and the way it is used are analyzed, optimized, reduced, simplified and unified.
- As much code as possible moves from Rust to QC, as long as efficiency does not drop.
- QC never generates Rust.
- **A value must travel with its facts.** qx and QC fail, at every execution level, on a value that has no facts. This holds by design.

## Stage 2: win every benchmark

Lua on AWFY and JS on JetStream, mostly with Futamura primitives and very rarely with core fixes, until each bench reaches:

| | Lua | JS |
| --- | --- | --- |
| Compared with | Lua 5.4, LuaJIT | Bun, Node (not QuickJS: it has no JIT) |
| Startup | < 0.75x | < 0.75x |
| Memory | < 0.75x | < 0.25x |
| Speed | > 2.0x | > 2.0x |

Any concept or principle that improves design and performance is welcome, as long as Futamura and Ershov purity stays. Win one bench at a time, on three levels:

- small algorithm primitives, to find and fix issues as precisely as possible;
- whole benches, to track the comparison;
- global paradigms and principles, to push DRY and SSOT and think from the foundations.

## Stage 3: typical VM problems are impossible by design

Research all the typical problems of JS and other dynamic-language VMs, such as memory leaks and garbage collection overhead. Not just those two: find them all, and make them impossible by design, with type systems.

## Stage 4: fewer lines

Apply the best concepts and principles to fold and reduce the lines of this codebase, and make it more unified, simpler and more efficient. Introduce or change QC concepts where that needs it, but keep QC a pure language.

## Stage 5: every step measured

- Break all execution flows down into exact steps with measurements. Go deep, zoom into each step, gather everything, and cut all waste and seams.
- Then get the most out of the Futamura principles and the flexibility of QC.
- Gather the little pieces into one big picture and solve it from the foundations: bottom up, following the big picture.
- Every inefficiency must be solved, in the order of Reach x Impact x Confidence / Effort.

## Stage 6: the theory is built in

- Put P1 to P3, typed Jones optimality and generalized partial computation into principles, type systems and runtime execution, so that they are built in by design.
- QC has types and facts, so measure how many static and dynamic (unknown) facts are folded in and how many are produced.

## Rules for anyone who pushes

- No GitHub CI: no workflow files on any branch. The check in push.sh is the check.
- Everything lands on v2-experimental through push.sh. No direct git push to that branch, merges included.
- Push to `v2-experimental` only with `bash push.sh` from your worktree, with everything committed. Never `git push` it by hand.
- push.sh merges the tip and runs the push check (`qx check all lua54 laws heap lua-heap wasm wast test262 --list tests/push-262.txt`) on the merged tree. It pushes only on `check: PASS`, and it queues behind other pushers. If the tip moves after the check passed, it joins the new commits, pushes once the joined tree builds and types (`qx show zero`), and then runs the check on the pushed tip. A join with conflicts stops.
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
