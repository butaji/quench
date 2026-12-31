# Mandelbrot

Counts the points of the Mandelbrot set.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Orbit of one point | inner loop | `orbit` |
| Bits put together to bytes | second loop | none yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 90.9 / 144.9 | 1.59 - | 0.31 + | 1312 / 2672 | 0.49 + |
| default | LuaJIT | 14.4 / 34.2 | 2.39 + | 0.31 + | 1840 / 2688 | 0.68 + |
| aot | C++ -O3 | 10.4 / 33.7 | 3.25 + | 0.16 + | 1248 / 3968 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `orbit` | 57.51 | 58.41 | 59.57 | 350.21 | 65.58 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Four points are worked out at once in wide registers | closed, 3.2x of C++ |
| no-jit | The interpreter goes round once per operation, and each float is taken out of its tag and put back | open |
