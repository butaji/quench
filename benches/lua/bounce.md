# Bounce

100 balls move 50 times in a box and count how often they turn at a wall.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Move and turn | `Ball:bounce` | `ball-step` |
| Random numbers | `Random:next` | none yet |
| Objects in a list | start of `bounce:benchmark` | none yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 253.7 / 534.9 | 2.11 + | 0.36 + | 1248 / 2864 | 0.44 + |
| default | LuaJIT | 36.1 / 76.1 | 2.11 + | 0.34 + | 2404 / 2932 | 0.82 - |
| aot | C++ -O3 | 9.5 / 12.3 | 1.29 - | 0.14 + | 1248 / 4008 | 0.31 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `ball-step` | 2.84 | 3.16 | 7.00 | 31.16 | 11.36 | 1.1 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A step is as fast as the C version, so 2x of C++ needs a better method than C's: two balls at once, or the coordinates apart from the objects | open |
| no-jit | A conditional add multiplied; it masks now. What an operation gives is known from the operation, not compared at run time | closed, 262 to 254 ms |
| default | Memory: 112 KB of compiler code too many. An order of its functions by calls gives at most 64 KB | open, one way tried and dropped |
| default | About 10 ms of each run are compiling | open |
