# EarleyBoyer

Two programs translated from Scheme: a parser for ambiguous grammars and a prover that rewrites terms.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Pairs made, mapped and turned | `sc_Pair`, `sc_map`, `sc_reverse` | `pair-lists` |
| A list searched for a symbol | `sc_assq`, `sc_memq` | no primitive yet |
| Terms compared and rewritten by recursion | `one_way_unify1`, `rewrite` | no primitive yet |

## Numbers

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 35.3 / 73.4 | 2.08 + | 0.69 + | 10472 / 11884 | 0.88 - |
| default | Node, Bun | 53.2 / 30.9 | 0.58 - | 0.66 + | 10628 / 33428 | 0.32 - |
| aot | C++ -O3, Bun compiled ahead | 350.2 / 14.6 | 0.04 - | 0.26 + | 14240 / 7440 | 1.91 - |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `pair-lists` | 0.66 | 2.75 | 8.22 | 30.96 | 22.45 | 4.2 |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| aot | The rules are a table of data with more than 64 places that make pairs; then all facts about pairs are given up | open |
| default, no-jit | Whether a value is a pair is asked by walking its prototypes | open |
| default | One row was left 160,000 times without a new version: 153 to 121 ms for four runs | closed: the cap on compiling again is gone |
| all | A pair takes 48 bytes, 16 in C | open |
