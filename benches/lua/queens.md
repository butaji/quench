# Queens

Places eight queens, ten times.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Free places asked in three lists | `get_row_column` | `board-search` |
| Mark, call itself, unmark | `place_queen` | `board-search` |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 154.3 / 282.2 | 1.83 - | 0.26 + | 1248 / 2724 | 0.46 + |
| default | LuaJIT | 26.5 / 64.6 | 2.44 + | 0.32 + | 1996 / 2804 | 0.71 + |
| aot | C++ -O3 | 6.6 / 8.4 | 1.27 - | 0.17 + | 1248 / 4000 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `board-search` | 0.23 | 0.43 | 1.52 | 8.25 | 2.48 | 1.9 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | Three questions one after the other are three branches, each guessed wrong half of the time. One branch for all three makes C 24 % faster (gcc 46.3 to 38.3 ms, clang 36.8 to 29.8) | open, next |
| aot | nil and false are two comparisons where the list isn't proven to hold only truth values | open; closed in Queens itself |
| no-jit | A call takes about 110 instructions, and branches are guessed wrong | open |


## Source and QC evidence

The source is [`queens.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/queens.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb`, the AOT trace recorded 144 fact walks and 29 open events. Peak row visits were 33,482. The largest function had 55 source rows, 1,431 residual rows and 7,200 instrumented instruction bytes. AOT printed 30,812 text bytes versus 5,633 bytes of default JIT text. The AOT image was 72,688 bytes.

In the baseline output directory, `./quench --no-jit awfy/queens.lua 1 1` and `./aot/queens 1 1` both printed `Queens ok 1`.

Next, keep column `c` in 1 through 8 and prove diagonal indices `c + r` and `c - r + 8` stay in 2 through 16 and 1 through 15. Confirm the emitted search has no generic array bounds or method-dispatch path for those accesses.
