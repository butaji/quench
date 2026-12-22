# JetStream 3.0: what counts as a win

JetStream is step 3 of the work order. Steps 1 and 2 come first: JavaScript passes test262 on the QC
kernel and is in the `quench` binary, then the interpreter and P1 to P3 are tuned. Until then this
page is the target, not a status.

## The win

Use the pinned shell workload list in [jetstream-suite.mjs](jetstream-suite.mjs). For each workload,
compare Quench with Bun, Node and QuickJS on the same machine. The peer that sets the bar can differ
per metric.

| Metric | Quench must achieve |
| --- | --- |
| Cold startup | < 0.75 × the fastest peer |
| Peak process RSS | < 0.25 × the smallest peer |
| JetStream workload score | > 2 × the best peer |

All inequalities are strict, on unrounded values. A missing, wrong, unsupported or timed-out run
leaves the workload unverified. A geometric mean cannot establish the goal: every workload wins on
its own.

Startup runs from process creation until the first workload iteration can start, loading and
compilation included. Report time to the first correct result beside it, so work moved past
readiness shows. Use the official per-workload score with its warmup and iteration rules. Record
absolute whole-process peak RSS in the same unit for every engine, with no baseline subtracted.

## How to work on it

Same as AWFY in Lua: one benchmark at a time, on three levels.

- **Workloads.** Rank failures by their ratio to the bar. Look for causes shared across rows. Never
  dispatch on a benchmark name.
- **Primitives.** Reduce a failing workload to its dominant operations (numeric loops, typed arrays,
  property access, allocation, strings, regular expressions). Measure them in exact instruction
  counts. If the needed speedup is S, a change that touches a fraction p of the time cannot reach it
  unless p > 1 − 1/S.
- **Paradigms.** Fix the cause once in the shared core (`mix`, the analysis engine, the printer, the
  shared JS and Lua definitions), so every language gets it.
