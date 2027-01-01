# List

Three linked lists are made, and `tail` calls itself to compare their lengths.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A linked list made | `make_list` | `list-build` |
| Which list is shorter | `is_shorter_than` | `list-shorter` |

## Numbers

Current Linux gate cost ratios are in [the Lua section of RICE](../RICE.md#lua-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5.1, LuaJIT without JIT | 216.2 / 496.8 | 2.30 + | 0.51 + | 1176 / 2324 | 0.51 + |
| default | Lua 5.5.1, LuaJIT | 57.6 / 333.9 | 5.80 + | 0.57 + | 1632 / 2332 | 0.70 + |
| aot | C++ -O3 | 11.4 / 30.2 | 2.65 + | 0.17 + | 1176 / 3844 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `list-build` | 2.33 | 12.15 | 24.90 | 39.25 | 59.25 | 5.2 |
| `list-shorter` | 1.84 | 1.85 | 5.23 | 7.83 | 10.09 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| no-jit | Each read of a field asks two things of the layout: is it the one met here, and do the fields lie outside the table. Tried: a table with outside fields remembered under another word, so that one compare answers both. List, Permute, NBody 4 to 5 % fewer instructions, but DeltaBlue 8 to 15 % more, as half of its reads go to module tables, whose fields lie outside | tried, dropped |
| no-jit | Half of the interpreter's instructions read memory, and it waits for those reads, not for work. `is it false` and `is it an object` read their constant each time. On x86-64 both are now asked against the one constant that r14 always holds: as many instructions, one read less | closed, List and Sieve 9 to 12 % faster, Queens 4 to 8 %, the others 0 to 3 % |
| aot | A node takes 3.2x of C, which never gives one back | open, all goals met |


## Source and QC evidence

The source is [`list.lua`](../../bench/are-we-fast-yet/benchmarks/Lua/list.lua), AWFY revision `715573ac44d5`.

At `845d5c54cb` on Linux x86-64, `target/aot/list` was **57,072 bytes**. The AOT trace recorded 145 fact walks and 30 open events, with 15,440 bytes of emitted AOT text. The main list access path is [`qc/lua/lists.qc`](../../qc/lua/lists.qc). Recursive calls and their register/stack behavior are handled by [`qc/print/x86.qc`](../../qc/print/x86.qc). Check the stable node layout and whether recursion reuses the same specialized body. Do not assume list lengths are compile-time facts merely because this input constructs fixed-size lists.

The verified short run `target/aot/list 1 1` printed `List ok 1`. Function-level generated code, timing, RSS and C++ comparison are pending.
