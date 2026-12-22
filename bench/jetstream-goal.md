# JetStream 3.0 acceptance and work order

## What constitutes a win

Use the pinned shell workload list in [jetstream-check.mjs](jetstream-check.mjs).
For each workload, evaluate default and no-JIT independently. For each mode,
take the three peer results from Bun, Node and QuickJS on the same machine.
The peer that sets the target can differ by metric.

| Metric | Quench must achieve |
| --- | --- |
| Cold startup | < 0.75 × minimum peer startup time |
| Peak process RSS | < 0.25 × minimum peer peak RSS |
| JetStream workload score | > 2 × maximum peer score |

All inequalities are strict. Compare unrounded values. Each workload has
18 comparisons across three peers, three metrics and two modes. A missing,
incorrect, unsupported or timed-out run leaves that workload unverified.
Keep every workload in the report, including any that need WebAssembly or
host APIs a peer lacks. A geometric mean cannot establish this goal.

Proposed startup boundary is process creation through readiness to start
the first workload iteration, including loading and compilation performed
before that point. Report time to first correct result separately to catch
work deferred past readiness. Use the official per-workload score, keeping
its warmup and iteration rules. Record absolute whole-process peak RSS in
the same units on every engine. Do not subtract a baseline.

## Check registration without running workloads

After building Quench with QX, run the checker against a local JetStream
checkout containing the pinned revision.

```sh
QX=target/release/qx QUENCH=target/quench node bench/jetstream-check.mjs /path/to/JetStream
```

The checker compares registration in default and no-JIT Quench against
Node, including the ordered scripts, preload declarations and iteration
settings. It checks the shared harness and workload scripts with QX.
Omit `QUENCH` for syntax and lowering checks alone. Neither check initializes
the driver, runs a workload or establishes a score.

## Verify individual workloads without timing

Run the separate correctness probes against the same pinned sources.
Choose one or more names from the example.

```sh
QUENCH=target/quench node bench/jetstream-verify.mjs /path/to/JetStream \
    octane-code-load proxy-mobx proxy-vue async-fs
```

Each probe runs one untimed iteration in a fresh Node context and in
each standalone Quench mode. The code-load probe checks the built-in
Closure and jQuery assertions and the final salt. The proxy probes check
successful completion only. The filesystem probe runs the workload's
validator and compares the file count, directory count and last file hash.
These checks omit the scoring driver and cannot establish a speed ratio.

## Before measurements

1. **Establish one source of semantics.** [QX](../src/bin/qx/dev/quench.rs) emits
   shared handlers and freezes three startup heaps. QX generates the JS compiler
   through P3 and P2 and keys the JS heap on the mix, interpreter and runtime
   sources. Verify this route through [Quench](../src/bin/quench-exp.rs)
   against the projection laws before collecting results. Use shared operation
   definitions for Rust, LLVM and Cranelift. Verify each lowering against
   the same execution cases, including exceptions, overflow and aliasing.
2. **Keep program structure static.** In the JS interpreter (`git show a5a751b94e:qc/js-interp.qc`),
   separate names, binding modes, lexical depths and resume positions from
   mutable cells, receiver values and arguments. Preserve dynamic lookup for
   proxies, `with` and direct eval. In [binding-time analysis](../qc/mix-bta.qc),
   track the selected field across calls and joins. Preserve argument
   effects, mutable snapshots and cell identity. Require zero static-path
   violations on QC, JS and Lua without relaxing declarations.
3. **Validate all three projections on each language.** Compare P1 execution
   to direct semantics. Check P2 residuals against P1 and execute both.
   Regenerate P3 and check the fixed point and committed compiler artifacts.
   Check that static inputs remain unchanged and repeated projection is
   deterministic. Audit remaining writes for ownership and observable
   effects. The source mutation ceilings alone cannot certify purity.
4. **Establish typed optimality.** Require zero unexpected generic operations
   on known types, interpreter dispatch and residual boxing on every corpus
   case. Separate structural validation from cost collection. Any required
   code-size bound needs a structural proof or an independent certificate
   before enabling measurement. The combined [Jones table](../src/qc/mix/jones.rs)
   includes cost collection and cannot serve as the first preflight.
5. **Verify workload coverage and modes.** The existing checker only parses
   and lowers scripts. Verify shell setup, workloads and expected results
   with timing disabled. Verify actual machine-code generation policy in
   each engine. Quench applies `--no-jit` during image adoption for all
   three languages. Check that executing JS leaves the tier compiler idle. Reuse a non-JIT peer's configuration explicitly in both modes.
   Pin engine revisions, build flags, hardware and suite revision.

## After the gates pass

Run fresh processes in interleaved order, retain raw samples and report
uncertainty for each comparison. A result straddling a threshold needs
more evidence. Revalidate the gates after compiler changes.

* **Workloads.** Rank failures by the largest ratio to their individual
  budgets. Identify common causes across rows. Retain the full suite as
  the acceptance test. Never dispatch on benchmark names.
* **Primitives.** Reduce failures to correctness cases for the dominant
  operations, such as numeric loops, typed arrays, property lookup,
  allocation, strings and regular expressions. For a fixed amount of work,
  if the required speedup is S > 1, an optimization touching a fraction p
  of execution time cannot suffice unless p > 1 − 1/S, even if that work
  becomes free. Apply this bound to fixed-work timings only.
* **Shared changes.** Compare the startup and memory budgets to the minimum
  cost of loading the runtime and live data. If that floor already exceeds a
  budget, prioritize smaller images, lazy initialization, compact layouts or
  shorter lifetimes. Improve the shared interpreter and typed primitives for
  both modes. Evaluate native compilation and code-cache choices against
  the remaining time and RSS budgets in default mode.
