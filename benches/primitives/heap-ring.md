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
