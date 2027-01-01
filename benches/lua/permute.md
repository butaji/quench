# Permute

All orders of six numbers, by swaps and calls of itself.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Swaps and calls | `permute` | `swap-recursion` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 271.4 / 581.6 | 2.14 + | 0.58 + | 1248 / 2344 | 0.53 + |
| default | Lua 5.5.1, LuaJIT | 15.5 / 48.3 | 3.12 + | 0.73 + | 1544 / 2372 | 0.65 + |
| aot | C++ -O3 | 6.7 / 22.8 | 3.40 + | 0.20 + | 1248 / 3804 | 0.33 + |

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
