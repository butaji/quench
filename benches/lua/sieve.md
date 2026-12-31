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
| no-jit | Lua 5.5, LuaJIT without JIT | 252.4 / 597.8 | 2.37 + | 0.38 + | 1248 / 2504 | 0.50 + |
| default | LuaJIT | 49.6 / 115.2 | 2.32 + | 0.37 + | 1852 / 3992 | 0.46 + |
| aot | C++ -O3 | 22.3 / 37.6 | 1.69 - | 0.21 + | 1248 / 3836 | 0.33 + |

| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `sieve` | 0.82 | 1.62 | 3.70 | 9.62 | 2.61 | 2.0 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The primitive fills its list from index 2 on and takes 2.5x of C. The program fills from 1 and is as fast as C | open: a list may begin at 2 |
| aot | As fast as C, so 2x of C++ needs fewer marks than C++ makes, or a cheaper one: bits in place of bytes, or marking from i * i on when that is proven to be the same | open |
