# Richards

## Source and hot path

V8 7.0.276.38 `benchmarks/richards.js` registers `runRichards`. It builds and runs a cooperative scheduler. `Scheduler.schedule`, `TaskControlBlock.run`, and the task `run` methods route packets and switch task state.

## Candidate native shape

Use an explicit scheduler state and a tight dispatch loop. Keep packet chains linked unless proven queue and lifetime facts permit a contiguous representation. Specialize task dispatch only where IDs and task kinds are known.

## QC facts to establish

- Queue head, tail, and packet link ownership
- Task IDs, priorities, and state values
- Packet lifetime across scheduling
- Loop bounds and whether scheduling creates nodes

The [chain C probe](../../bench/primitives/chain.c) and [chain Lua probe](../../bench/primitives/chain.lua) cover one linked stack transfer. Their facts concern node identity across relinking, a bounded stack index, and no new node. They do not establish scheduler queue or dispatch behavior.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 richards` passed no-JIT, default, and AOT checks against Node. Single-run times were 2.16, 6.82, and 0.55 ms. AOT build time was 0.151 s. These are diagnostics, not a projection budget.
