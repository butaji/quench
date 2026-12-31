# Splay

A tree of 8,000 nodes whose last asked node comes to the root; each node carries a small tree of data.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Way down with turns | `splay_` | `tree-splay` |
| Small trees made and dropped | `GeneratePayloadTree` | `tree-arrays` |
| Number turned into a text | `String(key)` | no primitive yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 60.4 / 121.2 | 2.01 + | 0.30 + | 59892 / 47348 | 1.26 - |
| default | Node, Bun | 72.4 / 43.7 | 0.60 - | 0.16 + | 61992 / 57864 | 1.07 - |
| aot | C++ -O3, Bun compiled ahead | 31.5 / 46.5 | 1.48 - | 0.16 + | 47144 / 55348 | 0.85 - |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `tree-splay` | 70.14 | 83.69 | 115.83 | 332.03 | 111.04 | 1.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| all | An object of two fields takes 48 bytes, 24 in C++ | open |
