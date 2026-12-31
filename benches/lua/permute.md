# Permute

All orders of six numbers, by swaps and calls of itself.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Swaps and calls | `permute` | `swap-recursion` |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 200.3 / 422.8 | 2.11 + | 0.29 + | 1248 / 2740 | 0.46 + |
| default | LuaJIT | 11.7 / 34.9 | 2.97 + | 0.28 + | 1864 / 2844 | 0.66 + |
| aot | C++ -O3 | 5.2 / 17.8 | 3.43 + | 0.15 + | 1312 / 3980 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `swap-recursion` | 1.54 | 0.94 | 1.77 | 29.14 | 2.89 | 0.6 |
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
