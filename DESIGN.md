# Quench: a reactive typed partial evaluator

The target design, from the design interview of 23 December 2026. It says where the code is going, not what it does today.
Counts are of commit 6b13bbc.

**Less means fewer concepts.** Of two designs that do one job, the one with fewer ideas wins, then the clearer one, then the shorter one.

## Rules

1. **Everything is data:** programs, code, facts, effects, operations, builtins. When code is awkward, fix the data.
2. **One fact, one home.** Share knowledge, not syntax: JS `+` and Lua `+` are different rules and stay apart.
3. **Facts travel with values.** A fact weakens only at a join, never at a rewrite, a store, a call or a pass border.
4. **QC is pure.** A function computes or returns effects as events; it never acts. Handlers fold events into state.
5. **State is `memo(f(events))`.** All derived state is a memo that knows what it read.
6. **Reactive, never guarded.** Reads trust facts. A write that breaks a fact retires what read it. Nothing polls.
7. **`mix` is the only engine.** Interpreters, op rows and builtins are data it specializes.
8. **Patterns over branches.** States and transitions are named; invalid states can't be written down.

### Where the rules need a definition

- **Guard or dispatch.** A guard tests a fact already established: never allowed. Dispatch learns something unknown (the type of a value from `JSON.parse`): allowed once, where the value enters.
- **Joins.** Where an int and a float meet, the fact is "int or float", and loops widen ranges so that analysis ends.
- **Where writes happen.** Only in handler code that `mix` generates. No QC source has a store.
- **Local mutation.** The Lisp Mindset Manifesto allows a plain local mutation where it reads better. QC does not: rule 4 wins.

## Decisions

| Area | Today | Target |
| --- | --- | --- |
| Kernel ops | `%add` is described in at least six files, QC and Rust | One QC row per op: types, meaning, range rule, effect |
| Facts about values | Five representations: `ty*`, `spans`, `paths`, `ints`, `kin` | One lattice, one engine; facts are part of the term |
| Signatures | About 5,300 `sig`, 1,480 `takes`/`gives` | Written only where inference fails; `qx` refuses a redundant one |
| Effects | 331 `changes`/`fills` declarations around direct stores; `ask!` events in `mix` | Events only; `changes`, `fills` and `%store` leave the language |
| Derived state | 8 `target/qx-*` directories, inline-cache sites, hot-code cells, the context of `mix` | One `memo` |
| JS builtins | 18,419 lines of JS in `qc/kernel/js*.qc`, Intl and Temporal included | Rows read by one engine; all of test262 still passes |
| Run modes | Default and `--no-jit` | Both stay |
| Landing | `push.sh`: queue, tickets, green-tree file | Checks memoized by the content they read; merge, check, push |

## Order

1. **Trial:** `%add`, `%load`, `%store`. It passes when:
   - each op is one row and its old copies are deleted;
   - a loop that fills an array through the `%store` handler compiles to the same machine code as today;
   - the loop has no test of a known fact, and a write that breaks the element type in mid-loop retires it and the answer is still right;
   - the element type proven at `%store` is known at `%load` without a second analysis.
2. **All op rows.**
3. **The fact engine,** which reads the type and range rules of the rows.
4. **Not ordered yet:** `memo`, fewer signatures, builtins as rows, landing.

## Open questions

1. **Booting.** If Rust loses most op bodies, does the seed start from a saved image or from a tiny op set? Needed before step 2.
2. **Retiring running code.** A loop whose fact breaks during a call can't return to its old code. How does its frame move to the general version?
3. **What starts a compile** when counters are gone? "When a fact settles" may compile code that runs once.
4. **The collector** is QC made almost entirely of writes. Can its handlers be fused away?
5. **Cost of writes.** A write that can't be proven to keep a fact must test it. Which workloads lose?

## Laws `qx` should gain

- The number of concepts (ops, passes, fact representations, cache mechanisms) only goes down.
- A pass whose output knows less than its input is refused (`watched` in `clean.qc` is the place).
- A test whose answer is a known fact is refused.
- A signature the checker can infer is refused.

## Reduction pass: where the tree stands

| Manifesto rule | Measured |
| --- | --- |
| Functions of at most 40 lines | Holds: none is longer, though many lines are very long |
| Files of at most 500 lines | 10 files are over; the longest are `native.rs` (708) and `clif-print.qc` (694) |
| Named slots, no magic numbers | At least 1,031 of 3,659 loads and stores use a bare number as the slot |
| No helper with a single use | About 5,000 of 12,656 functions are named once outside their definition, 1,735 of them under 120 characters. These are candidates: a helper that names a domain idea stays |

## README lines this replaces

- The 22,000-line QC cap (the tree has 47,706 lines, and nothing enforces it).
- "No checks while running", now rule 6 with guard and dispatch told apart.
- To fix as well: the link to `quench-limits.kq`, and the Rust line count (3,904; now about 2,600).
