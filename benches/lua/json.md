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
| no-jit | Lua 5.4, LuaJIT without JIT | 203.4 / 450.0 | 2.21 + | 0.46 + | 3120 / 5452 | 0.57 + |
| default | LuaJIT | 77.8 / 205.0 | 2.64 + | 0.48 + | 4828 / 9676 | 0.50 + |
| aot | C++ -O3 | 13.9 / 31.3 | 2.26 + | 0.17 + | 1248 / 4108 | 0.30 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `text-scan` | 0.54 | 1.98 | 4.43 | 27.38 | 9.48 | 3.7 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A character read and compared takes 3.7x of C | open, all goals met |
