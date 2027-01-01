# EarleyBoyer

Two programs translated from Scheme: a parser for ambiguous grammars and a prover that rewrites terms.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Pairs made, mapped and turned | `sc_Pair`, `sc_map`, `sc_reverse` | `pair-lists` |
| A list searched for a symbol | `sc_assq`, `sc_memq` | `list-search` |
| Vector of states, each a set of configurations; here the sets as lists (the program threads them through vectors) | `make_states`, `conf_set_adjoin`, `forw` | `state-sets` |
| Terms compared and rewritten by recursion | `one_way_unify1`, `rewrite` | `rule-rewrite` |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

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
| aot | A search reads each key's form (number or address) and tests the entry for null on every link; the key kind of an alist is not known from its construction | open |
| aot | The bound of the search loop and the sum are read from memory, not from constants | open |
| aot, default | A set holds configuration numbers that are tested as integers by a round trip through a double | open |
| all | A pair takes 48 bytes, 16 in C | open |
| aot | With more than 256 places that make pairs a pair takes 64 bytes instead of 24, as all facts about it go. With the places joined by hand mix passes its limit of visits | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/earley-boyer.js` registers `BgL_earleyzd2benchmarkzd2` and `BgL_nboyerzd2benchmarkzd2`. The generated Scheme-to-JavaScript workloads exercise Earley parsing and Boyer theorem proving with recursive procedures, tagged values, pairs, lists, and symbol/property operations.

## Candidate native shape

Use direct recursive calls and compact tagged-value tests where representation facts prove they are safe. Preserve list traversal and dynamic property semantics for general cases. Do not assume one structure layout applies to every Scheme object.

## QC facts to establish

- Closure captures and recursive call targets
- Pair and list lifetimes
- Exact numeric and tag distinctions
- Property shape

The [tree probe](../../benches/primitives/tree.js) covers a common node layout, nullable children, and common lifetime when no node escapes. It omits graph joins and does not stand in for parser states or Scheme list operations.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 earley-boyer` passed no-JIT, default, and AOT checks against Node. Single-run times were 84.56, 211.69, and 28.94 ms. AOT build time was 9.388 s. This is compatibility evidence only.
