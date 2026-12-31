# DeltaBlue

A solver for one-way constraints: plans are lists of objects whose methods are called in turn.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method calls on objects of several classes | `Plan:execute`, `Constraint:satisfy` | `virtual-calls` |
| A chain of multiply, add and store | `ScaleConstraint:execute` | `affine` |
| A hash map written in Lua, keys are objects | `Dictionary:at`, `at_put` | `hash-buckets` |
| Growing lists | `Vector:append` | `vector-append` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 135.7 / 548.6 | 4.04 + | 0.44 + | 28100 / 50172 | 0.56 + |
| default | LuaJIT | 145.5 / 406.5 | 2.79 + | 0.46 + | 29964 / 57456 | 0.52 + |
| aot | C++ -O3 | 15.8 / 24.3 | 1.54 - | 0.16 + | 11236 / 9612 | 1.17 - |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `virtual-calls` | 1.31 | 2.08 | 10.21 | 23.21 | 6.36 | 1.6 |
| `affine` | 0.70 | 1.01 | 1.62 | 9.71 | 5.13 | 1.4 |
| `hash-buckets` | 1.46 | 4.47 | 29.56 | 92.30 | 52.79 | 3.1 |
| `vector-append` | 0.38 | 1.53 | 2.68 | 8.08 | 3.21 | 4.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A call with four possible targets takes 1.6x of C | open, cause to be worked out |
| aot | Memory is about three times what is alive, since the collector copies | open |
