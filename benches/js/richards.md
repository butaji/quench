# Richards

The scheduler of an operating system with six tasks that send each other packets.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Method of an object chosen by its class | `TaskControlBlock.run`, the four `Task.run` | `virtual-calls` |
| Linked list: put at the end, take off the front | `Packet.addTo`, `Scheduler.schedule` | `chain` |
| State bits set, cleared and asked | `markAsHeld`, `isHeldOrSuspended` | no primitive yet |

## Numbers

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
