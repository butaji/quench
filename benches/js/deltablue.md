# DeltaBlue

## Source and hot path

V8 7.0.276.38 `benchmarks/deltablue.js` registers `deltaBlue`, which runs chain and projection tests. Hot work is in `Planner` propagation and constraint satisfaction, including `propagateFrom`, `addPropagate`, and the binary and scale constraints.

## Candidate native shape

Use stable field offsets and direct numeric field loads and stores inside propagation. Keep explicit worklists and graph links where constraints can be added or overridden.

## QC facts to establish

- Variable and constraint layouts
- Known strength ordering and propagation direction
- Worklist capacity
- When override links can change

The [affine probe](../../bench/primitives/affine.js) maps to DeltaBlue and tests 64 multiply/add/store links. Its facts are stable field offsets, bounded positive residues, and private bindings. It does not prove graph traversal, constraint ordering, or dynamic object layout.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 deltablue` passed no-JIT, default, and AOT checks against Node. Single-run times were 22.62, 15.21, and 0.61 ms. AOT build time was 2.302 s. No reviewed projection budget is claimed here.
