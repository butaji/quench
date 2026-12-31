# Ideas from FTLC

[FTLC](https://github.com/rysana-os/ftlc) is a compiler for C and C++ with its own optimizer and printer, read at 0.5.10. Ideas are taken, never code. Each
row is tried in a round of the primitive it can help, before anything is invented, and keeps its result. The files are in its `src/`.

A **fact** goes into what mix knows of a value, a **way** gets a price beside the ones there are, a **rule** goes into [rules.qc](../qc/mix/rules.qc).

| Idea | File | Could help | For us | Result |
| --- | --- | --- | --- | --- |
| A value that is whole or a fraction where ways meet stays a fraction all along, if one of the ways computes it | ir/narrow.cpp 303 | `grid-sweep`, `vector-class` | fact: one form for each place | in: `one-form?` in facts.qc. RayTrace aot 43 to 34 ms |
| The range of a counter from the test at the loop's end, refused if a step could overflow | ir/ranges.cpp 26 | `big-multiply-add` | fact | partly there, `bounded-by` |
| A test in front of a loop with the same bound holds inside, also for `i + 1` | ir/ranges.cpp 252 | `grid-sweep`, `big-multiply-add` | fact | not tried |
| Overflow of a product decided from both ranges; else one compare of the upper half | ir/ranges.cpp 81, 359 | `big-multiply-add` | fact, way | first half there, `mul-fits` |
| Both halves of one number put together again are the number | ir/simplify.cpp 1262 | `big-multiply-add` | rule | not tried |
| An operand of `or` whose bits the mask behind it drops goes away | ir/simplify.cpp 984 | `big-multiply-add` | rule | not tried |
| `lo <= x and x < hi` is one compare without sign | ir/simplify.cpp 762 | `text-codes` | rule | not tried |
| Three or more equal tests of one number are one bit in a mask | ir/condchain.cpp 68 | `text-codes`, `virtual-calls` | way | not tried |
| Where ways meet only to be told apart again, each goes on by itself; at most 8 steps are copied | ir/jumpthread.cpp 414 | `grid-sweep`, `tree-splay` | way | in for ways of other forms: `forms-meet?` in mix.qc. `text-codes` aot 30.4 to 14.1 instructions, C 12.8 |
| A state known at the end of a round jumps straight to its code | ir/state_threads.cpp 60 | `text-codes` | way | there: a known number is a step |
| A test that never changes in a loop stands in front of two loops, 100 steps at most | ir/unswitch.cpp 12 | `grid-sweep` | way | partly there: a loop that wishes a form becomes two |
| What a round stored is what the next one loads from the neighbour place | ir/loadpromote.cpp 81 | `grid-sweep` | fact | partly there: the same place, not a neighbour |
| Calls that only make room or are rare don't end what is known of fields | ir/loadpromote.cpp 284 | `pair-lists` | fact | there |
| A store ends only what is known of places of its own kind; how many kinds there are has no limit | ir/alias.cpp 684 | `pair-lists` | fact | not tried: our sets give up at 64 |
| A load in both ways behind a test goes in front of it | ir/licm.cpp 212 | `tree-splay` | rule | not tried |
| An object whose fields are only read and written becomes a value for each field | ir/memory.cpp 617 | `vector-class` | fact | there, `alone` |
| A store that every way overwrites before a read is dropped | ir/dse.cpp 39 | `vector-class`, `pair-lists` | rule | partly there |
| Work that only one way needs moves into it | ir/branches.cpp 954 | `vector-class` | rule | not tried |
| Each analysis asks a cheap question first: is there a loop, a fraction, a chain of tests | ir/pipeline.cpp 198 | compiling | order | not tried |
| Large functions of over 128 blocks lose the dear analyses | ir/pipeline.cpp 235 | compiling | price | not tried |
| A call is opened if its body costs no more than the call: 12 and 1 to 2 for each argument and result | ir/inline.cpp 1878 | `virtual-calls`, `vector-class` | price | partly there |
| A function with one caller left is opened there and then dropped | ir/inline.cpp 2090 | compiling, size | price | not tried |
| Six steps of test in front of a function are copied, the rest stays a call | ir/inline.cpp 739 | `tree-splay` | way | there: `guard-call` |
| A result is remembered as a function of all it used, equal functions are compiled once | ir/pipeline.cpp 978 | compiling | order | not tried |
