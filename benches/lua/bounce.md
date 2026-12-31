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
| no-jit | Lua 5.5, LuaJIT without JIT | 354.4 / 732.5 | 2.07 + | 0.38 + | 1248 / 2568 | 0.49 + |
| default | LuaJIT | 48.2 / 111.6 | 2.32 + | 0.38 + | 2152 / 2908 | 0.74 + |
| aot | C++ -O3 | 13.2 / 18.3 | 1.39 - | 0.20 + | 1248 / 3936 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `ball-step` | 4.89 | 4.91 | 11.17 | 48.34 | 17.02 | 1.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | A step is as fast as the C version, so 2x of C++ needs a better method than C's: two balls at once, or the coordinates apart from the objects | open |
| no-jit | A conditional add multiplied; it masks now. What an operation gives is known from the operation, not compared at run time | closed, 262 to 254 ms |
| default | Memory: 112 KB of compiler code too many. An order of its functions by calls gives at most 64 KB | open, one way tried and dropped |
| default | About 10 ms of each run are compiling | open |
