# List

Three linked lists are made, and `tail` calls itself to compare their lengths.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| A linked list made | `make_list` | `list-build` |
| Which list is shorter | `is_shorter_than` | `list-shorter` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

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
