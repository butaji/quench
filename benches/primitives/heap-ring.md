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
