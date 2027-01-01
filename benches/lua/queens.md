# Queens

Places eight queens, ten times.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Free places asked in three lists | `get_row_column` | `board-search` |
| Mark, call itself, unmark | `place_queen` | `board-search` |
| Three occupancy lists tested | `get_row_column` | `board-lookup` |
| Occupancy fields set and restored | `place_queen` | `board-restore` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 181.9 / 395.0 | 2.17 + | 0.43 + | 1176 / 2328 | 0.51 + |
| default | Lua 5.5.1, LuaJIT | 43.8 / 95.3 | 2.18 + | 0.53 + | 1548 / 2340 | 0.66 + |
| aot | C++ -O3 | 5.8 / 11.6 | 2.00 + | 0.25 + | 1176 / 3844 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `board-search` | 0.75 | 1.52 | 5.04 | 26.13 | 8.47 | 2.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | Three questions one after the other are three branches, each guessed wrong half of the time. One branch for all three makes C 24 % faster (gcc 46.3 to 38.3 ms, clang 36.8 to 29.8) | done: a list of truth values is read as a word of 0 or 1, and mix asks for all three words at once where reading ahead can't fail. Queens 12 % faster in time (25 pairs), with 11 % more instructions |
| aot | nil and false are two comparisons where the list isn't proven to hold only truth values | open; closed in Queens itself |
| aot | When `a and b and c` became one question, what b and c had read was forgotten at the join and read again in each row of the board | done: `reads-stay` (qc/mix/mix.qc). 7.3 to 6.2 ms |
| aot | Every value went to memory and back around a call. In C, keeping the three list addresses in registers over the call takes the same search from 5.2 to 4.3 ms | done: each finished function notes which registers it and its callees leave alone, and which only ever held one word from a fixed address (`SPARED-BY`, qc/print/print.qc). 6.2 to 5.8 ms |
| aot | `movzx; and; test` where C has `and` with the byte in memory | done: `byte-here` (qc/print/x86.qc). 5.8 to 5.0 ms, 2.2x of C++ |
| no-jit | A call takes about 110 instructions, and branches are guessed wrong | open |


## Source and QC evidence

The source is [`queens.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/queens.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, the AOT trace recorded 144 fact walks and 29 open events. Peak row visits were 33,482. The largest function had 55 source rows, 1,431 residual rows and 7,200 instrumented instruction bytes. AOT printed 30,812 text bytes versus 5,633 bytes of default JIT text. The AOT image was 72,688 bytes.

In the baseline output directory, `./quench --no-jit awfy/queens.lua 1 1` and `./aot/queens 1 1` both printed `Queens ok 1`.

Next, keep column `c` in 1 through 8 and prove diagonal indices `c + r` and `c - r + 8` stay in 2 through 16 and 1 through 15. Confirm the emitted search has no generic array bounds or method-dispatch path for those accesses.

## Linux no-JIT investigation

The earlier isolated primitive sample at `845d5c54cb` divided by 1,965 search steps per invocation. The refreshed `board-search` row above uses 876 steps, so its absolute ns-per-step values supersede the earlier figures. The before/after ratio from that investigation is unchanged because both sides used the same divisor.

The isolated `board-search` primitive on x86-64 measured C at 0.21 ns per step and AOT at 0.23 ns per step, a 1.1x AOT/C gap. Its Lua kernel reads three boolean occupancy lists with `and`; the C kernel combines the three occupancy bytes with bitwise `&`. AOT trace totals were 63,234 printed text bytes before and after the experiment. The printed projection records had the same per-body instruction byte counts. The trace does not expose a symbol map for the primitive's generated blocks, so the exact machine-code sequence for the search body remains unverified.

I tried a general `lua-truth` change in a detached worktree. It used existing `F-BOOL` facts to compare proven booleans directly with `TRUE`, keeping the nil, false, and JavaScript fallbacks. The first primitive sample moved default from 1.27 to 1.21 ns per step and no-JIT from 7.81 to 7.54. Later samples varied: the baseline measured 1.19 and 8.29, while the candidate's full Queens no-JIT runs measured 133.9 ms and 139.9 ms against baseline runs of 140.7 ms and 138.0 ms. The full workload result was not consistent enough to support a speedup. I rejected the interpreter change and did not carry it into the checkout.

## f64 no-JIT list-index trial

On f64c2296be, the general `bool-list-get` path checked `int? k`, then called `list-index k`, which repeated the same tag check. I tried replacing that helper call with `int-of k - LIST-BASE` after the existing integer guard. This is equivalent for every key entering that branch, including out-of-range integers, and leaves the base-0 path unchanged.

`round.py --code --language lua board-search` was unchanged: 13.30 C, 23.93 AOT, 148.15 default, and 291.51 no-JIT instructions per step. Three CPU-4 full Queens runs with 15 startup samples and 3 measured runs each printed the same verified answer; no-JIT run medians were 131.519, 137.138, and 164.036 ms. Paired f64 baselines were 135.738 and 133.944 ms. The single faster result was not repeatable, so the change is rejected and the original `list-index` call remains. A 3-run no-JIT Permute check also verified its output at 151.55 ms.

A separate compound-predicate rewrite of `lua-truth` also did not help: no-JIT stayed at 291.51 instructions per board-search step and AOT rose to 28.06. It is rejected as well.
