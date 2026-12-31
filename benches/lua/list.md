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
| no-jit | Lua 5.5, LuaJIT without JIT | 273.8 / 541.8 | 1.98 - | 0.34 + | 1248 / 2356 | 0.53 + |
| default | LuaJIT | 51.4 / 364.5 | 7.09 + | 0.25 + | 1720 / 2752 | 0.62 + |
| aot | C++ -O3 | 13.6 / 34.4 | 2.53 + | 0.21 + | 1248 / 3944 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `list-build` | 2.37 | 16.34 | 25.32 | 61.96 | 56.12 | 6.9 |
| `list-shorter` | 1.87 | 1.84 | 5.44 | 7.90 | 8.18 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A node takes 3.2x of C, which never gives one back | open, all goals met |
