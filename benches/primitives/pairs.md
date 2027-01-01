# Squared pair distances

## Workload

One round creates sixteen points, computes the squared Euclidean distance for every `i < j` pair (all 120 distances), then sums those values. It preserves the actual per-pair arithmetic; the checksum is not replaced with a closed-form aggregate.

## C layouts and timing

I compared five C shapes on Linux x86-64 with 15 alternating pairs of 100,000 and 300,000 rounds. Each value is the slope in nanoseconds per round. All versions returned `0`, `573223`, `3975686`, and `57635332` at 0, 1, 7, and 100 rounds.

| C shape | ns/round | Change from malloc baseline |
| --- | ---: | ---: |
| Heap AoS, one malloc per round | 79.83 | baseline |
| Stack AoS, materialized 120 distances | 78.10 | -2.2% |
| Stack SoA, scalar loop, materialized distances | 71.81 | -10.0% |
| Stack SoA, AVX2 with per-block scatter | 68.12 | -14.7% |
| Stack SoA, AVX2 vector accumulation | 48.13 | -39.7% |

The current C source keeps coordinates in stack-local `x`, `y`, and `z` arrays. It computes each pair's `dx*dx + dy*dy + dz*dz` in AVX2 lanes, masks out `j <= i`, and horizontally sums the result once. It skips the lower eight point lanes when `i >= 7`. The scalar fallback also uses stack coordinates. GCC's x86-64-v3 disassembly contains `vpmulld`, `vpaddd`, and `vpcmpgtd` in the distance loop.

Coordinate ranges bound a distance to 26,960. A vector lane accumulates at most 22 such values across the two blocks, so the signed 32-bit lane sum stays below 600,000. The final round sum also fits in a signed 32-bit word.

## JS and Lua code shape

`python3 benches/round.py --code --language js pairs` and the Lua equivalent showed these Callgrind dynamic instructions per distance for the original top-level JS probe and the local Lua probe.

| Mode | JS top-level probe | Lua locals |
| --- | ---: | ---: |
| AOT | 237.31 | 35.26 |
| Default | 1,190.79 | 167.88 |
| No-JIT | 1,473.47 | 483.62 |

The current AVX2 C implementation recorded **10.68 Callgrind instructions per distance**, down from 14.92 for the vector-scatter version.

A private JS-only scope test wrapped the same loop in an IIFE. Its counts fell to 166.30 AOT, 283.99 default, and 612.43 no-JIT, with identical answers. The checked-in JS source remains top-level so this probe does not silently change its scope model. The actual NBody pair loop, Bounce `Ball:bounce`, and RayTrace vector/shape methods already run inside functions with local variables. Their shared hot work is object-field reads and numeric arithmetic, not top-level variable lookup.

The focused kernels measured 36.60 instructions per pair for Lua NBody forces, 36.24 per ball step for Lua Bounce, and 473.91 per ray/shape for JS RayTrace. The RayTrace probe also allocates temporary `Vector` values. These are kernel diagnostics and do not identify a single cause for the full-workload gaps.

## Rejected COVER lower-bound trial

I tried deriving `least-count` as `max(made-count, COVER)` for the Lua pairs path. It produced no instruction-count change: C 10.68, AOT 35.29, default 163.13, and no-JIT 493.66 instructions per distance. The trial is rejected on both proof and cost grounds. `COVER` is a globally joined high bound that includes future writes; it does not guarantee a minimum at an earlier read. A lower-bound fact would need a dominating write, no earlier length observation, no conditional or skipped write, no early exit, a nonzero trip, and no alias. A read inside the filling loop is a negative case because future writes cannot justify its current value.

## Pair-forces C layout probe

I compared the checked-in pointer-array/heap layout with a temporary `B b[6]` stack array and unchanged pair arithmetic. Both GCC `-O3 -march=x86-64-v3 -ffp-contract=off -fwrapv` binaries returned `0` at 1 round and `13300` at 100,000 rounds. The exact 10,000-round `run.by_hand` Callgrind total was 3,738,846 instructions, down from 4,002,880 for the heap baseline. The checked-in C reference therefore costs 36.00 instructions per pair; Quench AOT costs 36.60. An earlier 24.60 slope was invalid because dead-code elimination removed work in the short run. This is a workload-specific layout change, not a Quench rule; no source change is proposed.

A d13a7e784d JS scope-control rerun wrapped the entire probe in an IIFE and passed the same checksum checks. Its instruction slopes were 152.35 AOT, 628.68 default, and 606.54 no-JIT, effectively unchanged from the top-level run (152.34, 628.57, 606.46). This wrapper is not a useful fix for the current probe. Earlier private tests used a different function-local shape and are not comparable to this rerun.

The integer loop-vectorizer remains a deferred idea, not a measured rejection. This work did not add an x86 packed-integer operation or loop-vectorization rule; the backend would need those general mechanisms before such a candidate can be evaluated.

## Same-register square signed-zero fact

On the private `0150598357` baseline, the JS AOT `pairs` probe used a multiplication path that checked whether each result could be negative zero. A product whose two operands are the same register is a square, and a square cannot be `-0`: `-0 * -0` is `+0`. `products-told` now accepts that existing `js-product` path when the operands match, alongside the existing proof that signed zero is unobservable. This avoids repeating the signed-zero check for squares; coercions and mixed-type operations still use their normal paths.

`benches/round.py --code --language js pairs` preserved the checksum and measured these instructions per distance before and after:

| Mode | Before | After |
| --- | ---: | ---: |
| AOT | 152.34 | 145.93 |
| Default | 238.23 | 229.22 |
| No-JIT | 585.38 | 585.38 |

The Lua probe was unchanged at 10.68 / 35.30 / 163.79 / 489.91 instructions per distance (C/AOT/default/no-JIT). `benches/work.py --write pairs.js` reduced its saved requirement from 18,524,798 to 17,755,449 instructions; the C comparison remains 0 of 1. A basic JS regression now checks negative zero, both infinities, NaN, and a negative finite square against Node. Default, no-JIT, and AOT outputs match `tests/basic.txt`.

## d13a7e784d probe rerun

`benches/round.py --code --language lua pairs` and its JS equivalent passed checksum comparison across C, AOT, default, and no-JIT. On Linux x86-64, the instruction slopes per distance were:

| Probe | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| Lua | 10.68 | 35.69 | 168.78 | 493.66 |
| JS | 10.68 | 152.34 | 628.57 | 606.46 |

The Lua AOT hot path loads each of three coordinate fields from both point objects, subtracts, squares with three scalar `imul`s, and accumulates three times. C does this arithmetic in YMM lanes with packed subtract, multiply, and add instructions. The isolated AOT/C instruction ratio is 3.34x. The JS probe's top-level scope adds global lookup work, so it is not representative of RayTrace's function-local pair loop.

## Field helper scope trial

On the same d13a7e784d worktree, I changed the shared Lua `field-at` helper from `def` to `ahead` to test whether opening its call scope would let mix reuse known field facts. The trial preserved answers in both languages' `pairs` probes and in Lua `pair-forces` across C, AOT, default and no-JIT.

The pair probe counts were unchanged to the displayed precision: Lua AOT/default/no-JIT 35.69/168.78/493.66 and JS 152.34/628.37/606.46. For the related NBody pair-forces kernel, the trial was 36.60/125.69/1174.90 instructions per pair; the original helper measured 36.60/125.70/1174.90. `benches/run.py --language lua pair-forces` measured 2.92/2.97/5.64/64.47 ns per pair in the trial and 2.91/2.98/5.21/61.84 after reverting it (C/AOT/default/no-JIT). The small AOT movement is 0.01 ns and the other timing movements do not show a consistent improvement. I reverted the helper change and rejected this scope trial.

## RICE pairs guard-dispatch trial

On a private `122ffa7e20` build, the validated JS AOT `pairs` probe costs 152.33 instructions per squared distance against 10.68 for its AVX2 C control (14.26x). The default and no-JIT counts are 239.23 and 587.84. `benches/round.py --code --language js pairs` checked the same result in C, AOT, default and no-JIT. `benches/work.py --quench target/quench pairs.js` passed the saved instruction and output guard.

The AOT disassembly attributes the hot recurring work to array element reads: each `p[k]` or `q[k]` path carries table, slot and allocation-bound checks. Point construction and its constant remainder arithmetic appear in much smaller blocks (about 0.12 executions per pair versus about 0.88 for the inner access blocks). The C control keeps coordinates in stack arrays and reduces all pair arithmetic with AVX2 packed operations.

I tried opening the generic `lua-index` helper, then the shared `lua-index-at` and `index-known` helpers, one at a time, to let mix specialize constant array indexes more directly. The JS counts stayed at 152.33/239.23/587.84. The Lua pairs counts stayed at 35.29/163.13/487.69, and Lua pair-forces stayed at 36.60/120.00/1,157.90. Output checks and the `work.py` guard passed. These helper-scope changes did not remove the generated access checks, so I reverted them and rejected this trial. A loop-invariant cache for repeated immutable reads would be a separate, larger compiler change.

The same square fact was rechecked against the `595d8adf03` board: AOT fell from 152.34 to 145.93 instructions per distance, default from 238.23 to 229.22, and no-JIT stayed at 603.13. A five-run RayTrace check on the `0150598357` baseline and square-only `61c5c3dbcd` candidate measured no-JIT at 10.772 and 11.390 ms, default at 12.294 and 11.875 ms, and AOT at 1.036 ms for both; RSS matched. All outputs matched. These noisy timings do not support a speed claim.

## fcf3967e42 call-analysis and missing-fact probe

On a private `fcf3967e42` build, `benches/round.py --code` verified identical pair checksums in C, AOT, default, and no-JIT. The instruction slopes per squared distance were:

| Probe | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| Lua | 10.68 | 34.01 | 161.04 | 490.53 |
| JS | 10.68 | 30.81 | 215.34 | 614.96 |

I moved the `made-function?` argument scan into `enters-bound?`, after its row-budget, bound-state, register-budget, callee-rows, facts, and stays-closed guards. `args-looked-up` already snapshots the call arguments. The scan reads them through `given-in` → `in-short` → `simple`, which can create a constant register, so moving it changes when that register is created. I also moved the read-only `on-the-way` frame scan into the one rejection clause that uses it, after that clause's `entered`, `needed`, and by-place guards. The pair counts and checksums stayed unchanged. With the same `target/quench aot <source> <image>` command, same input and output paths, and CPU 3 under `bench/callgrind.py`, Lua build work fell from 612,547,177 to 605,768,495 instructions (−1.1%), and JS from 1,495,363,525 to 1,480,421,555 (−1.0%).

A separate shortcut that removed `or-missed` from the `i < list-count` branch was rejected. `list-count` does not prove every earlier slot is nonnil: removing a middle value leaves a hole while later values remain. On that candidate, Lua `{1,2,3}` with `t[2]=nil` and `__index` returning `99` changed from `99, 3` to `nil, 3`. A JS sparse array with an inherited `Array.prototype[1] = 44` changed from `44, 5` to `undefined, 5`. The branch must retain its missing-value behavior unless the existing facts prove a no-nil list.

`benches/lacks.py` counted the same open questions before and after the call-analysis change: 3,023 for `pairs.lua`, 7,602 for `pairs.js`, and 2,028 for `vector-alloc.lua`. `vector-alloc.lua` also remained at 5.00/87.21/247.87/1,367.46 C/AOT/default/no-JIT instructions per coordinate on both builds. The most common missing fact was `ways met` (1,168, 2,256, and 462 respectively), followed by a word of a room (654, 1,121, 270) and loop facts (224, 536, 103). These counts describe open questions, not instructions or proven optimization opportunities. `benches/work.py --quench target/round/shared/quench pairs.js pairs.lua` passed its saved work/output guards (3.4× and 3.9× versus C). Lua and JS sparse-hole and inherited-index cases matched the fcf baseline in default, no-JIT, and AOT.

## Rejected caller-local argument scratch

I separately tried moving the argument snapshot from `space` to `(fresh 64)` when the call has at most eight arguments. Pair outputs and `--code` checks passed; Lua counts were unchanged, and JS default moved from 215.34 to 215.31 instructions per distance with other modes unchanged. The build Callgrind run then failed with Quench's `js: stack overflow` while processing `pairs.js`. Since this adds 64 bytes to every active `call-made` frame and produced no useful work reduction, I rejected the stack-local scratch trial.

## Rejected empty-join guard

On the private `0b0e8827a6` tree, after upstream `220bf8b8e5` began replaying only the other ways in `all-know`, I tried skipping the body when the first way's entry count is zero. This is sound: both loops over that way's `[start,end)` entries are empty, and each `knows-again` only records temporary `note!` writes that `undo mark` restores, including repeated writes to one address. No `alive-cell?` test or entry merge can survive the empty range. A temporary `--costs` event counted the calls before the guard; the tested workloads had no empty joins at all: `pairs.js` 0/5,432, `pairs.lua` 0/2,041, `vector-alloc.lua` 0/1,592, `vector-class.lua` 0/1,727, `vector-class.js` 0/3,335, and `pair-forces.lua` 0/4,188.

The guard preserved generated output and checksums in both pair probes. `round.py --code` remained at JS 10.68/30.81/215.22/614.95 and Lua 10.68/34.01/161.03/490.51 C/AOT/default/no-JIT instructions per squared distance. With identical `target/quench aot <source> /tmp/empty-pairs-<language>-build.aot` commands under Callgrind on CPU 3, compiler work rose from 1,488,055,894 to 1,488,066,758 instructions for JS and from 606,820,006 to 606,824,088 for Lua. Since the guard never fired in these workloads and added work, I reverted it.
