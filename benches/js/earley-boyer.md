# Earley-Boyer

## Source and hot path

V8 7.0.276.38 `benchmarks/earley-boyer.js` registers `BgL_earleyzd2benchmarkzd2` and `BgL_nboyerzd2benchmarkzd2`. The generated Scheme-to-JavaScript workloads exercise Earley parsing and Boyer theorem proving with recursive procedures, tagged values, pairs, lists, and symbol/property operations.

## Candidate native shape

Use direct recursive calls and compact tagged-value tests where representation facts prove they are safe. Preserve list traversal and dynamic property semantics for general cases. Do not assume one structure layout applies to every Scheme object.

## QC facts to establish

- Closure captures and recursive call targets
- Pair and list lifetimes
- Exact numeric and tag distinctions
- Property shape

The [tree probe](../../bench/primitives/tree.js) covers a common node layout, nullable children, and common lifetime when no node escapes. It omits graph joins and does not stand in for parser states or Scheme list operations.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 earley-boyer` passed no-JIT, default, and AOT checks against Node. Single-run times were 84.56, 211.69, and 28.94 ms. AOT build time was 9.388 s. This is compatibility evidence only.
