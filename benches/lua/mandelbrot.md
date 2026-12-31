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
| no-jit | Lua 5.5, LuaJIT without JIT | 134.4 / 197.3 | 1.47 - | 0.45 + | 1248 / 2376 | 0.53 + |
| default | LuaJIT | 22.3 / 48.9 | 2.19 + | 0.40 + | 1832 / 2600 | 0.70 + |
| aot | C++ -O3 | 14.9 / 49.3 | 3.31 + | 0.23 + | 1248 / 3816 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `orbit` | 85.76 | 87.99 | 89.04 | 512.74 | 101.50 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot, default | Four points are worked out at once in wide registers | closed, 3.2x of C++ |
| no-jit | The interpreter goes round once per operation, and each float is taken out of its tag and put back | open |
