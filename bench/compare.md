# Choosing performance tests

Start with the operation the change can affect. Check output against the reference
before comparing costs. Use the same build profile, inputs and CPU affinity.
Measure default and no-JIT separately. For default mode include both short runs
that pay compilation costs and long runs that can recover them.

| Change | Direct measurement | Application | Control |
| --- | --- | --- | --- |
| Lua integer table writes | index_set, index_append, index_offset_set | AWFY Richards | index_get, array_alloc |
| Lua local index plus or minus an integer literal | index_offset_get, index_offset_set | AWFY Sieve | index_get, index_set |
| JS integer and float operand dispatch | mixed_numeric.js | JetStream navier-stokes, including its numeric solver | Lua Sieve |
| Initialization | zero outer iterations or JS readiness and peak RSS | fresh process per workload | long-run time separately |

For a Lua offset change, check the four primitives independently. The plain
variants never execute offset arithmetic. A lack of improvement there is expected.

```sh
for p in index_offset_get index_offset_set index_get index_set; do
    python3 bench/compare.py "$before" "$after" --mode both --primitive "$p" --inner 1000000 --runs 9
done
python3 bench/compare.py "$before" "$after" --mode both --lua sieve --inner 3000 --runs 5
```

For numeric dispatch, compare the printed sums with Node. Use Callgrind on
each no-JIT binary to distinguish an instruction reduction from timing noise.

```sh
node bench/prims/mixed_numeric.js
for q in "$before" "$after"; do
    valgrind --tool=callgrind "$q" --no-jit bench/prims/mixed_numeric.js
done
python3 bench/compare.py "$before" "$after" --mode both --js navier-stokes --jetstream "$jetstream" --js-full --runs 1
```

The JS probe only runs one iteration. Navier–Stokes checks the result on frame
15, so use the full driver for correctness and its per-workload score. The
driver reads the pinned Git revision. Bun uses a classic script context to
preserve the shell workload's receiver semantics. Report that loader when
comparing startup. The harness samples Linux VmHWM and can miss the final
peak. A timeout or missing RSS leaves the corresponding comparison open.

Alternate execution order and repeat on the same core. When comparing on two
cores, swap assignments. If improvements reverse, report the variation and
investigate before accepting a speed claim or rejecting the change. An
instruction reduction alone does not establish a wall-time win.
