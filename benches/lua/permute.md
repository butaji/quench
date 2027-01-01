# Permute

All orders of six numbers, by swaps and calls of itself.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Swaps and calls | `permute` | `swap-recursion` |
| Only the calls | `permute:permute` | `self-call` |
| Only the swaps | `permute:swap` | `swaps` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 295.1 / 578.0 | 1.96 - | 0.47 + | 1176 / 2340 | 0.50 + |
| default | Lua 5.5.1, LuaJIT | 16.4 / 54.1 | 3.30 + | 0.60 + | 1500 / 2332 | 0.64 + |
| aot | C++ -O3 | 6.9 / 23.5 | 3.41 + | 0.23 + | 1176 / 3844 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `swap-recursion` | 2.22 | 1.12 | 2.34 | 37.99 | 2.52 | 0.5 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | None found: 0.6x of the time of C | closed |


## Source and QC evidence

The source is [`permute.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/permute.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, AOT's largest function had 128 source rows, 15,306 peak row visits, 1,705 residual rows and 7,540 instrumented instruction bytes. The AOT trace recorded 66 fact walks and 40 open events. AOT printed 34,287 text bytes, compared with 10,190 bytes of default JIT text. The AOT image was 77,360 bytes.

In the baseline output directory, `./quench --no-jit awfy/permute.lua 1 1` and `./aot/permute 1 1` both printed `Permute ok 1`.

Next, show recursive `permute(n - 1)` contexts specialize for depths 5 through 0 and that each swap keeps both array indices in 1 through 6. Compare the resulting recursive call and indexed-store rows with the unspecialized seed.
