# Queens

Places eight queens, ten times.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Free places asked in three lists | `get_row_column` | `board-search` |
| Mark, call itself, unmark | `place_queen` | `board-search` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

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
