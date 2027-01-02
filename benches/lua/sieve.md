# Sieve

Finds the primes up to 5,000.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Fill, ask and mark | `sieve` | `sieve` |
| Flags set in a new list | `sieve:benchmark` | `flags-fill` |
| Multiples marked | `sieve.sieve`, inner loop | `flags-mark` |
| Each flag asked | `sieve.sieve`, outer loop | `flags-ask` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 230.3 / 593.1 | 2.58 + | 0.42 + | 1176 / 2456 | 0.48 + |
| default | Lua 5.5.1, LuaJIT | 48.1 / 120.6 | 2.51 + | 0.46 + | 1308 / 2460 | 0.53 + |
| aot | C++ -O3 | 16.2 / 24.9 | 1.54 - | 0.19 + | 1176 / 3856 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `sieve` | 0.67 | 1.71 | 2.05 | 9.48 | 3.07 | 2.6 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The primitive fills its list from index 2 on and takes 2.5x of C. The program fills from 1 and is as fast as C | open: a list may begin at 2 |
| aot | Each mark waited for the one before it and asked if it was the last | done: four marks at once with one question (`four-at-once`, qc/print/laid.qc), 18.7 to 15.6 ms |
| aot | The hot loops lie in the text of the ways that call something, whose loops were placed by luck: 15 or 19 ms for the same instructions | done: loops there count too if one line of 64 bytes can hold them (`all-notes`, qc/print/print.qc) |
| aot | Best hand-written C on the same machine, same work: four marks at once 14 ms, and the next prime found eight flags at a time 13 ms, against 23.5 ms of C++. So about 1.8x is what this algorithm allows, 2.0x would need 11.7 ms | evidence; what is left is mostly wrongly guessed ends of short loops |


## Source and QC evidence

The source is [`sieve.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/sieve.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, the AOT trace recorded 14 fact walks and 20 open events. Peak row visits were 40,620. The largest function had 35 source rows, 785 residual rows and 3,610 instrumented instruction bytes. AOT printed 10,146 text bytes versus 3,503 bytes of default JIT text. The AOT image was 46,512 bytes.

In the baseline output directory, `./quench --no-jit awfy/sieve.lua 1 1` and `./aot/sieve 1 1` both printed `Sieve ok 1`.

Next, check the live-flag branch and strided stores at the normal 5,000 limit and the existing 4,097 remainder case. The compiled loop must preserve the final partial stride and return 669 and 564 primes respectively.

## x86-64 stride probe

On Linux x86-64, GCC `-O3` keeps the stride in a register: the inner mark loop uses `addl %r13d, %ecx`, then a byte store at `16(%rsp,%rsi)`, followed by a bound compare and backward branch. Quench's emitted Sieve body unrolls five marks and uses register `add` for each `k += i`; the loop counter and prime count each use `add $1` in the baseline.

The x86 printer now uses `inc` for QC integer addition by literal 1 when the destination is already the source register. The Sieve body shrank from 193 to 191 bytes, with both increments emitted as `inc`. This case is safe because QC has no carry-flag operation, and the following control flow uses explicit compares or tests. Other increments that need a different destination keep their existing `lea` path.

Against the same post-merge baseline, the 5,000-entry AOT image shrank from 50,288 to 46,320 bytes. Nine `1 3000` runs printed `Sieve ok 1`; median process time moved from 11.275 ms to 10.926 ms. The full test suite passed in all three modes. Across the 14 AWFY AOT images, summed size fell by 384 bytes. `permute` grew by 4,096 bytes while Sieve shrank by 3,968 bytes; `quench` stayed at 2,031,616 bytes and `quench-js` at 2,039,808 bytes. The x86 qx image fell from 589,824 to 585,728 bytes. Keep the scoped increment because it shortens the loop body and the aggregate image size did not regress.
These figures are from the earlier x86 printer probe at `1222e2fd3f`; the Lua 5.5.1 table above is a later measurement and supersedes its whole-workload timings.

## Upper-bound regression

On Linux x86-64, I compared the upper-step fix with a private no-threshold control that changed only the boundary arm back to `-1`. All runs used the same AWFY Sieve work (`1` outer, `3000` inner iterations of the 5,000-entry sieve), and every executable printed `Sieve ok 1`.

| Build | Median, ms | Range, ms | Samples |
| --- | ---: | ---: | ---: |
| Upper-step fix, AOT | 12.325 | 11.956–13.387 | 15 |
| No-threshold control, AOT | 12.538 | 11.867–13.939 | 15 |
| AWFY C++ `-O3` | 14.425 | 13.758–17.147 | 15 |

The fixed and no-threshold AOT images are byte-identical at 48,704 B. Their QX block traces both contain 20 printed blocks, 10,494 text bytes, 10,760 block bytes, and 302 relocations. The threshold boundary fix therefore preserves the Sieve AOT result; the measured change belongs to other counter-bound cases.
