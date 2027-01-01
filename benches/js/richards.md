# Richards

The scheduler of an operating system with six tasks that send each other packets.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method of an object chosen by its class | `TaskControlBlock.run`, the four `Task.run` | `virtual-calls` |
| Linked list: put at the end, take off the front | `Packet.addTo`, `Scheduler.schedule` | `chain` |
| State bits set, cleared and asked | `markAsHeld`, `isHeldOrSuspended` | [task-state](../primitives/task-state.md) |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 2.1 / 5.2 | 2.53 + | 0.32 + | 708 / 3188 | 0.22 + |
| default | Node, Bun | 2.5 / 7.0 | 2.79 + | 0.17 + | 860 / 19344 | 0.04 + |
| aot | C++ -O3, Bun compiled ahead | 1.4 / 2.4 | 1.77 - | 0.17 + | 500 / 3636 | 0.14 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
<!-- end -->

## Differences to the best version

| Mode | Difference | State |
| --- | --- | --- |
| default | A function was compiled before its rounds had paid for it: 6.4 ms, 2.6 now | closed: `ROUNDS-PER-VISIT` in heat.qc |
| no-jit | A local was copied before each use in an operation | closed: `uncopied` in parse.qc |
| aot | 1.4 ms with 20 runs; the class of a task is asked at each call where C++ jumps through one table | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/richards.js` registers `runRichards`. It builds and runs a cooperative scheduler. `Scheduler.schedule`, `TaskControlBlock.run`, and the task `run` methods route packets and switch task state.

## Candidate native shape

Use an explicit scheduler state and a tight dispatch loop. Keep packet chains linked unless proven queue and lifetime facts permit a contiguous representation. Specialize task dispatch only where IDs and task kinds are known.

## QC facts to establish

- Queue head, tail, and packet link ownership
- Task IDs, priorities, and state values
- Packet lifetime across scheduling
- Loop bounds and whether scheduling creates nodes

The [chain C probe](../../benches/primitives/chain.c) and [chain Lua probe](../../benches/primitives/chain.lua) cover one linked stack transfer. Their facts concern node identity across relinking, a bounded stack index, and no new node. They do not establish scheduler queue or dispatch behavior.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 richards` passed no-JIT, default, and AOT checks against Node. Single-run times were 2.16, 6.82, and 0.55 ms. AOT build time was 0.151 s. These are diagnostics, not a projection budget.

## Linux fixed-work native comparison

At `dcafb077bd` on Linux x86-64, a 15-sample interleaved AOT gate compared
Quench with the dynamic and static fixed-storage C Richards schedulers and Bun
AOT. The C programs use the V8 COUNT=1000 workload and verify exactly 2,322
queues and 928 holds. Quench measured 0.130 ms startup, 0.171 ms run and 384
KiB peak RSS. The dynamic C reference measured 0.463 ms, 0.512 ms and 512 KiB.
Static C measured 0.363 ms, 0.380 ms and 620 KiB. Bun AOT measured 1.833 ms,
1.651 ms and 15,508 KiB. All outputs matched. Quench meets the static C and
Bun gates. Its RSS equals the dynamic C-derived 0.75 limit at 384 KiB.

A 100-schedule probe separated the body from process startup. Per scheduler,
Quench AOT measured 37.286 microseconds, dynamic C 24.404 and static C 24.254.
The one-shot gate pass comes with lower Quench startup, not a faster scheduler
body. Build commands and measurement details are in the [fixed-storage native
reference](../native/README.md).

## Current-source no-JIT RSS diagnosis

On Linux x86-64 at `c11dd12e37`, the same no-JIT launcher used by the board
reported peak RSS of 384 KiB for an empty JS source, 480 KiB for `base.js`,
624 KiB after adding the Richards source, and 624 KiB with all JS definitions
loaded. This is a four-point diagnostic, not a gate comparison. The Richards
addition is 15,776 source bytes. Process-start peak and full-run peak were the
same at each point, so the measured maximum had already occurred by the end of
startup and parsing. The additional full definitions and the completed run did
not raise it.

During a separate live-process sample, RSS was 400 KiB for `base.js` and 464
KiB for base plus Richards, with anonymous/private-dirty memory rising from
116 to 172 KiB. That is a 64 KiB steady-state increase and a 144 KiB peak
increase. These readings establish that most of the observed peak delta is not
resident after startup. They do not yet identify which parser allocation or
temporary causes it. The pinned f5 gate table above remains the published
comparison; these c11 readings are a later diagnostic and do not replace it.

A private parser-frame-size trial was also rejected. Reducing `PARSER-SIZE`
from 272 to 248 failed with a type/region conflict. A value of 264 compiled,
but peak RSS stayed at 624 KiB. Startup and full-run time shifted from 0.422
to 0.589 ms and 1.782 to 1.727 ms, respectively, so that timing difference
did not establish a benefit. No parser-frame change is included in the source.
