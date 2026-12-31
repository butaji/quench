# Json

Reads a text of JSON into objects.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Text read character by character | `Parser:read` | `text-scan` |
| Objects and lists made | `JsonObject:add`, `JsonArray:add` | none yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.5, LuaJIT without JIT | 294.1 / 624.2 | 2.12 + | 0.48 + | 3016 / 5756 | 0.52 + |
| default | LuaJIT | 107.4 / 267.0 | 2.49 + | 0.52 + | 4880 / 9668 | 0.50 + |
| aot | C++ -O3 | 21.4 / 67.9 | 3.17 + | 0.20 + | 1248 / 4212 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-scan` | 0.78 | 2.93 | 6.47 | 42.31 | 14.00 | 3.8 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A character read and compared takes 3.7x of C | open, all goals met |
