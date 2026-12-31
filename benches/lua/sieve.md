# Sieve

Finds the primes up to 5,000.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Fill, ask and mark | `sieve` | `sieve` |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 184.8 / 430.0 | 2.33 + | 0.26 + | 1248 / 2940 | 0.42 + |
| default | LuaJIT | 33.9 / 79.1 | 2.33 + | 0.28 + | 1856 / 4016 | 0.46 + |
| aot | C++ -O3 | 15.1 / 19.0 | 1.26 - | 0.18 + | 1248 / 3936 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `sieve` | 0.44 | 1.07 | 1.37 | 7.18 | 2.16 | 2.4 |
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
