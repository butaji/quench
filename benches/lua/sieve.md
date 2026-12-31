# Sieve

Finds the primes up to 5,000.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Fill, ask and mark | `sieve` | `sieve` |

## Numbers

<!-- numbers -->
Linux sample against Lua 5.5.1 and LuaJIT with JIT disabled. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 252.4 / 597.8 | 2.37 + | 0.38 + | 1248 / 2504 | 0.50 + |
| default | LuaJIT | 49.6 / 115.2 | 2.32 + | 0.37 + | 1852 / 3992 | 0.46 + |
| aot | C++ -O3 | 22.3 / 37.6 | 1.69 - | 0.21 + | 1248 / 3836 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `sieve` | 0.82 | 1.62 | 3.70 | 9.62 | 2.61 | 2.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The primitive fills its list from index 2 on and takes 2.5x of C. The program fills from 1 and is as fast as C | open: a list may begin at 2 |
| aot | As fast as C, so 2x of C++ needs fewer marks than C++ makes, or a cheaper one: bits in place of bytes, or marking from i * i on when that is proven to be the same | open |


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
