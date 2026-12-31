# List

Three linked lists are made, and `tail` calls itself to compare their lengths.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A linked list made | `make_list` | `list-build` |
| Which list is shorter | `is_shorter_than` | `list-shorter` |

## Numbers

<!-- numbers -->
Historical Linux sample. Its no-JIT comparison used Lua 5.4 and LuaJIT without JIT. Refresh this table with Lua 5.5 using `bench/awfy/board.py` and `benches/fill.py` before treating it as current. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 194.0 / 408.9 | 2.11 + | 0.30 + | 1312 / 2676 | 0.49 + |
| default | LuaJIT | 37.5 / 271.2 | 7.22 + | 0.25 + | 1720 / 2780 | 0.62 + |
| aot | C++ -O3 | 9.7 / 24.5 | 2.52 + | 0.18 + | 1312 / 3984 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `list-build` | 0.80 | 2.57 | 7.92 | 16.87 | 39.72 | 3.2 |
| `list-shorter` | 1.29 | 1.29 | 3.73 | 5.54 | 4.04 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A node takes 3.2x of C, which never gives one back | open, all goals met |


## Source and QC evidence

The source is [`list.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/list.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/list` was **57,072 bytes**. The AOT trace recorded 145 fact walks and 30 open events, with 15,440 bytes of emitted AOT text. The main list access path is [`qc/lua/lists.qc`](../../qc/lua/lists.qc). Recursive calls and their register/stack behavior are handled by [`qc/print/x86.qc`](../../qc/print/x86.qc). Check the stable node layout and whether recursion reuses the same specialized body. Do not assume list lengths are compile-time facts merely because this input constructs fixed-size lists.

The verified short run `target/aot/list 1 1` printed `List ok 1`. Function-level generated code, timing, RSS and C++ comparison are pending.
