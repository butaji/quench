# Splay

## Source and hot path

V8 7.0.276.38 `benchmarks/splay.js` uses `SplayRun` on the tree created by `SplaySetup`. Hot methods include `insert`, `remove`, `find`, `splay_`, and `Node.prototype.traverse_`.

## Candidate native shape

Use direct pointer chasing and key comparisons with rotations expressed as local link rewrites. Allocation and tree shape remain data dependent. Do not flatten the tree or assume balance. Splay operations change the root on access.

## QC facts to establish

- Node field layout and key ordering
- Parent and child link updates
- Whether nodes escape
- Exact tree-size bounds

The [tree probe](../../bench/primitives/tree.js) covers inserts and searches with nullable children and common node layout. It omits rotations, deletion, and the benchmark's long-lived workload.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 splay` passed no-JIT, default, and AOT checks against Node. Single-run times were 164.72, 165.69, and 83.92 ms. AOT build time was 0.425 s. Check the Splay projection budget separately before claiming a budget pass.
