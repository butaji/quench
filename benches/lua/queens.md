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
| no-jit | Lua 5.5, LuaJIT without JIT | 217.6 / 406.4 | 1.87 - | 0.41 + | 1248 / 2368 | 0.53 + |
| default | LuaJIT | 42.2 / 90.9 | 2.15 + | 0.33 + | 1928 / 2748 | 0.70 + |
| aot | C++ -O3 | 10.5 / 14.1 | 1.34 - | 0.18 + | 1248 / 3872 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `board-search` | 1.20 | 1.54 | 4.97 | 32.00 | 8.34 | 1.3 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | Three questions one after the other are three branches, each guessed wrong half of the time. One branch for all three makes C 24 % faster (gcc 46.3 to 38.3 ms, clang 36.8 to 29.8) | open, next |
| aot | nil and false are two comparisons where the list isn't proven to hold only truth values | open; closed in Queens itself |
| no-jit | A call takes about 110 instructions, and branches are guessed wrong | open |
