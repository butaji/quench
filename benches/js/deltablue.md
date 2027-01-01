# DeltaBlue

Keeps a chain and a projection of constraints satisfied while values change.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Inherited method called on two subclasses | `Constraint.prototype.satisfy` on `UnaryConstraint` and `BinaryConstraint` | `inherited-call` |
| Method of an object chosen by its class | `Constraint` and its four kinds | `virtual-calls` |
| List that grows and is read by index | `OrderedCollection`, `Plan` | `vector-append` |
| A plan walked: each constraint writes one variable | `Plan.execute` | `plan-walk` |
| Value goes down a chain of links | `Plan.execute`, `ScaleConstraint.execute` | `affine` |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 3.0 / 7.7 | 2.57 + | 0.35 + | 840 / 3376 | 0.25 + |
| default | Node, Bun | 4.7 / 10.1 | 2.14 + | 0.20 + | 1968 / 22944 | 0.09 + |
| aot | C++ -O3, Bun compiled ahead | 4.4 / 3.0 | 0.70 - | 0.15 + | 544 / 3876 | 0.14 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| default | Compiled too early: 7.0 ms, 4.7 now | closed with Richards |
| aot | A constraint can be one of many classes, so its fields are found at run time | open |
| aot | The second mixing knew only the kind of an object, so each write of a variable ended what was known of the list that the plan walks. Rows say now which object it is: `plan-walk` 35 to 30 instructions per constraint, as many as C++ | closed |
| aot | In the program itself a rare call in the loop (arithmetic of a scale constraint) still ends it: list, count and length are loaded again in each round. Loading them again behind rare calls in the second mixing keeps them, EarleyBoyer needs 3.6 % less, but `digit-shifts`, `project` and `grid` 25 to 35 % more: too much goes round | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/deltablue.js` registers `deltaBlue`, which runs chain and projection tests. Hot work is in `Planner` propagation and constraint satisfaction, including `propagateFrom`, `addPropagate`, and the binary and scale constraints.

## Candidate native shape

Use stable field offsets and direct numeric field loads and stores inside propagation. Keep explicit worklists and graph links where constraints can be added or overridden.

## QC facts to establish

- Variable and constraint layouts
- Known strength ordering and propagation direction
- Worklist capacity
- When override links can change

The [affine probe](../../benches/primitives/affine.js) maps to DeltaBlue and tests 64 multiply/add/store links. Its facts are stable field offsets, bounded positive residues, and private bindings. It does not prove graph traversal, constraint ordering, or dynamic object layout.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 deltablue` passed no-JIT, default, and AOT checks against Node. Single-run times were 22.62, 15.21, and 0.61 ms. AOT build time was 2.302 s. No reviewed projection budget is claimed here.

## Pinned native C++ reference

The AWFY C++ planner can serve as a reference after matching its worklist and
projection behavior to V8 v7. Its projection loop initializes source values
from 1 through 100, while V8 v7 initializes them from 0 through 99; the native
build adjusts that loop and its two projection checks. V8 worklists remove the
last item (`Array.pop`), while AWFY vectors remove the first; the build changes
the copied vector helper to last-item removal. V8 resatisfies removed
constraints by strength priority while retaining insertion order for ties; the
build uses a stable sort with the same strength order. The C++ chain test
destroys its edit constraint before the planner ends, while V8 leaves it
active; the native build omits that cleanup. Projection changes still destroy
their edits. Both versions run `chainTest(100)`, `projectionTest(100)`, 100
chain updates, and ten updates per projection change. C++ `DEFAULT` has the
corresponding V8 `NORMAL` stay strength. Source provenance and license notes
are in
[the AWFY license file](../../bench/are-we-fast-yet/LICENSE.md).

Build the reproducible dynamic and static references and check their 0/1
outputs with:

```sh
benches/native/build-deltablue /tmp/deltablue-native-dynamic
STATIC=1 benches/native/build-deltablue /tmp/deltablue-native-static
/tmp/deltablue-native-dynamic 0
/tmp/deltablue-native-dynamic 1
/tmp/deltablue-native-static 0
/tmp/deltablue-native-static 1
```

The zero count prints nothing and one prints `DeltaBlue 1`, matching V8 v7.
The d13 3-run comparison was:

```sh
python3 bench/v8v7.py \
  --reference aot /tmp/deltablue-native-dynamic \
  --reference aot /tmp/deltablue-native-static --runs 3 /tmp/v8v7 deltablue
```

All Quench and native outputs matched Node. The pinned d13 Quench AOT measured
0.305 ms startup, 0.507 ms run, 384 KiB peak RSS, and a 238,976-byte image.
The 3-run comparison passed the dynamic C++ runtime threshold and missed the
static C++ threshold of 0.301 ms, so the workload remains incomplete. The
comparison output is in
[`deltablue-native-d13.log`](../numbers/diagnostics/deltablue-native-d13.log).
