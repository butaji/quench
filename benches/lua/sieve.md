# Sieve

Finds the primes up to 5,000.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Fill, ask and mark | `sieve` | `sieve` |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | Lua 5.4, LuaJIT without JIT | 184.8 / 430.0 | 2.33 + | 0.26 + | 1248 / 2940 | 0.42 + |
| default | LuaJIT | 33.9 / 79.1 | 2.33 + | 0.28 + | 1856 / 4016 | 0.46 + |
| aot | C++ -O3 | 15.1 / 19.0 | 1.26 - | 0.18 + | 1248 / 3936 | 0.32 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `sieve` | 0.44 | 1.07 | 1.37 | 7.18 | 2.16 | 2.4 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The primitive fills its list from index 2 on and takes 2.5x of C. The program fills from 1 and is as fast as C | open: a list may begin at 2 |
| aot | As fast as C, so 2x of C++ needs fewer marks than C++ makes, or a cheaper one: bits in place of bytes, or marking from i * i on when that is proven to be the same | open |
