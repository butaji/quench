# Heap ring retention probe

This probe keeps a bounded live set of cell objects while repeatedly reading an older retained cell and replacing the next ring slot. It exercises allocation, survivor retention, and collection pressure in the same simple loop. The C, Lua, and JS sources are [heap-ring.c](heap-ring.c), [heap-ring.lua](heap-ring.lua), and [heap-ring.js](heap-ring.js). C uses an inline cell array as the optimal bounded-storage control; its `i >= CAPACITY` test derives whether an old slot is occupied, so it stores no separate live flag. The managed-language versions retain object cells.

`benches/round.py` verified equal output across the C, AOT, default, and no-JIT paths for both frontend implementations. Its primitive count is per step. The full-workload `benches/work.txt` gate uses 100,000 rounds, so the 16,384-slot ring wraps six times and checks reads from retained cells. The C and both Quench AOT programs print `969772176`; Callgrind counted 4,973,981 C instructions for Lua and 4,973,990 for JS, versus 15,554,921 Lua and 29,300,899 JS instructions. The measured primitive instruction counts per step were:

| Frontend | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| Lua | 50.00 | 130.82 | 478.43 | 809.87 |
| JS | 50.00 | 273.09 | 494.74 | 826.61 |

These are primitive operation counts, not full-program speed estimates. To reproduce, run `python3 benches/round.py --language lua heap-ring` and `python3 benches/round.py --language js heap-ring` with Valgrind available.

## Growth policy trial

I tried a shared heap growth discount of 256 KiB in `qc/on/linux.qc` and compared isolated before/after executables on CPU 1. A five-run alternating comparison gave Havlak AOT RSS of 22,720 KiB before and 22,336 KiB after. For JS Splay AOT, the paired five-run comparison moved RSS from 27,648 KiB to 27,392 KiB, while the gate is 26,997 KiB. Lua DeltaBlue AOT moved from 11,940 KiB to 11,300 KiB. The Splay gate remained missed, so the change did not close a target gap.

Larger discounts were not safe: at 384 KiB, one paired Splay comparison grew RSS from 27,648 KiB to 46,464 KiB. At 512 KiB, DeltaBlue grew to 14,244 KiB from 11,940 KiB. Timing samples varied substantially between runs and are not used to claim a speed change. I reverted the policy edit; this probe does not justify changing heap policy.

The ring is a focused bounded-survivor diagnostic, not a model of the full live graph or allocation shape in Havlak, Splay, or DeltaBlue. Its mapping to those workloads in `primitives.tsv` only prioritizes follow-up work; it does not make this probe a replacement for full-workload gates.

The rejected Linux `HEADROOM` calibration trial and its retained board evidence are documented in [heap-ring-headroom.md](heap-ring-headroom.md).

## High-survival fill-window trial (rejected)

On the private `0150598357` build, I changed only Linux `FILLING` from 1 to 0. The `heap-budget` growth branch adds another half of the live set only when the collection is growing, `made > HEADROOM`, `live > made`, and `freed * 8 < made` (less than one eighth of `made` was reclaimed). This trial removes that extra half.

The 100,000-step ring continued to print `969772176` in C, AOT, default, and no-JIT. Five interleaved peak-RSS runs showed no material ring change: C 1,036–1,040 KiB, Lua AOT 2,656–2,660 KiB, default 5,260 KiB, and no-JIT 3,980–3,984 KiB. `benches/round.py` instruction slopes were unchanged: Lua 144.83 AOT, 481.43 default, and 809.88 no-JIT per step; JS 275.09, 396.02, and 837.58.

With 15 starts and 3 runs on CPU 1 against the verified per-workload C++ references, DeltaBlue AOT peak RSS fell from 12,300 to 11,176 KiB while its C++ reference was 7,472 KiB. Havlak stayed at 24,084 KiB against 6,656 KiB C++. The full 14-program AOT board met 30/42 checks; the DeltaBlue and Havlak memory gates still missed. The reduction did not close a gate, and the focused ring did not show a measurable RSS change. I restored `FILLING = 1` and rejected the policy change.

## Signed high-product plus input fusion

On the clean `d408e7d25d` source, the x86 printer now recognizes an adjacent `mulh(x, fixed)` followed by `mulh_result + x` when the result has one use and `x` is already in a general register outside RAX, RDX, and RSP. It assigns the high product to RDX and emits `lea dest,[rdx+x]`, replacing the prior `mov dest,rdx; add dest,x`. Other multiply-high uses keep the ordinary printer path.

The pinned control was QX `a07564fa39a7a95fac4074388840b81389354ae1745570efebb53309223cfd64`, Quench `fced451d5a5810127293a2b63ae324dde6784ecdfa660f7c8e9bfd2896471fab`. The candidate was QX `43200ad2eb285545fb62cbb4f30757302f22c69a91af6da37c2582344e66c89d`, Quench `7f54514ab7124aeadcbafd47a30865f75e354018b7c64890403330cb0e4c6ae6`. Both Quench images are 12,103,680 bytes; both QX images are 647,168 bytes.

`round.py --code` for heap-ring measured C at 50.00 instructions per step and AOT at 154.91 before, 151.91 after. Default stayed 439.82 and no-JIT stayed 815.29. Queue-append is unchanged at C 21.64, AOT 38.36, default 66.84, and no-JIT 349.67: its `% 5` path does not use this pattern.

The full `benches/work.py` sweep used the same `target/round/shared/quench` path for both images. Only these measured counts changed: heap-ring 16,384,546 to 16,084,546, shade-color 12,197,005 to 12,097,005, and ray-reflect 2,221,973 to 2,221,972. All other work rows matched. The existing heap-ring work limit is still missed, so this is a measured reduction rather than a gate pass. `tests/answers.py` passed 115 algorithms in all three modes. `tests/lua.lua` and `tests/basic.js` passed no-JIT, default, and AOT; the Lua fixture includes signed minimum/maximum quotient-remainder and multiple-use checks.

The earlier Lua-only modulo rewrite on the 2f snapshot was rejected independently. Its sign-mask form raised heap-ring AOT/default/no-JIT slopes from 154.91/439.82/815.29 to 157.91/447.82/823.29. Adding a bounds-transfer rule recovered heap-ring AOT to 151.91 and reduced its work count by 300,000, but left default/no-JIT elevated. The printer fusion above does not change modulo semantics or no-JIT output.

## Recheck after the b8d upstream merge

I rebuilt the upstream-only `b8d0275551` tree and the same tree with this x86 fusion, then ran `benches/work.py` with both executables copied to the same `target/round/shared/quench` path. The control QX and Quench were `4b88c11baa03cd6158b00fd14a88204fc00e9bb746bea97a0a51740312e6073e` and `721c7098e68013f1448822f656f786497f1bff02e0871345c97c5c44b50c7b4d`. The candidate QX and Quench were `ca1ded7b6c0ec3943b6b3668144bd032dd1cb88089a04dc1f7b99606af0a717c` and `d0c35450abc8cc16f0db4f3580b66194871c53b4d8d78d0fe0935ff4904879f9`.

The candidate still reduces heap-ring by 300,000 instructions (15,148,318 to 14,848,318) and leaves queue-append unchanged at 2,581,698. It also reduces rule-rewrite by 10 and sweep-solve by 10. The same 11 work rows miss in both images; no additional work row regressed. The 70-operation comparison produced identical output and the same baseline misses in both images. The heap-ring work gate remains over budget.

On the merged candidate, `tests/answers.py` passed all 115 algorithms in all three modes. `tests/lua.lua` and `tests/basic.js` passed in no-JIT, default, and AOT modes. The full release suite still has upstream failures on this merged source: the Jones fixture reaches a later `cold call kept rows or lost code` assertion after its stale step-source expectation is corrected, phase 2 exits nonzero, phase 3 reports inherited work/kept misses, and phase 4 reports DeltaBlue AOT at 385,168 bytes over its 352,256-byte cap. The same later Jones assertion occurs in the upstream-only control.
