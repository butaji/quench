# Design of v2-minimal

Follow Futamura, Jones typed optimality (nothing of an interpreter is left) and generalized partial computation (fold what can be proven,
not only what is known).

## One pipeline, one form

text -> parser -> rows -> mix -> fewer rows with facts -> printer -> machine code -> image

- **Rows** ([qc/core/rows.qc](qc/core/rows.qc)) are the only form of a program, for Lua and for QC. The parser writes them, the interpreter runs
  them, mix reads rows and writes rows, the printer reads them backward.
- **The core is tiny:** constants, `if`, functions and calls, machine operations. The `loop` row only writes a self-call in place: mix has
  no rule for loops that a function calling itself doesn't have.
- **QC defines itself.** Its interpreter, the Lua definition, tables, collector, mix and printer are QC, in these rows, and go through the same mix.
- **mix walks forward once.** Each value is made once, in its final form, with its facts; one small proof step per operation. No stage follows it.
  It also checks the types: it refuses code whose facts don't fit.
- **A plain word is a number or an address, never both.** How it is used says which, also through calls and rooms, and qx refuses a program where the two
  meet ([qc/qx/kinds.qc](qc/qx/kinds.qc)). `(int p)` and `(pointer n)` turn one into the other. Only a constant may stand where a value of the language is wanted.
- **Only mix makes a result.** `result` is a type: printers take nothing else, and qx refuses a place in a program, or a row of the
  interpreter, that would be left in one.
- **Pure unless said.** Each folder of qc is a layer. It changes its own rooms, names none of a layer behind it, and changes of those in front only what
  is declared `given` there: these are the hidden arguments, and `grep '(given'` lists them. The reader refuses the rest.
- **mix and the printer know nothing about Lua.** What can't be proven, such as "this way is rare", is stated beside the function.

## Facts are never lost

Every useful answer mix discovers should either eliminate work immediately or survive for the next consumer: the next operation, the next round,
caller and callee, the printer, the collector.

1. **Fact:** what is known of one place, always in one form: its value, kind, range, contents, and who else holds it.
2. **Run:** mix runs the one definition on facts. What is known is computed now, the rest becomes code. Each piece of code is made once per set of
   facts it needs, up to a limit; beyond that, the two most alike become one.
3. **Write:** only a write ends a fact, and only the facts about what it wrote. What a function changes is worked out once (`effect-in`), and one place ends
   facts by it (`end-facts`).
4. **Question:** one place asks (`put-question`), and only what no fact answers (`answer-of`). With `--blocks` it names the fact that is missing.

## Three modes, one definition

- `--no-jit` runs the definition.
- The default mixes a hot function once, in full quality. Its facts start from what the run saw. If one breaks, the interpreter goes on, and the
  function is compiled wider if that happens often.
- `aot` mixes the whole program from its entry.

**Default and `aot` are the same projection, with `aot` having a bit more facts, and both come from the interpreter's definition.** So a rule asks for a
fact, never for the mode. What isn't known doesn't fire. The one real difference is that `--no-jit` makes no machine code at run time.

## qx and quench

- `qx` optimizes all system programs to the limit. `quench` only does (the system parts the user's program needs) x (the user's program).
- A system block is **closed** (no user fact can improve it: machine code and the fact of its result) or **open** (what qx mixed from its rows, and what lies
  ahead of each that decides). qx works out which. The interpreter's rows stay with qx, which refuses to write a quench that holds any.
- The Rust seed only interprets QC, to start the first build. No Rust in a finished binary.

## Lua

- The whole language and its library, as the test suite of 5.4 asks for them ([tests/suite.sh](tests/suite.sh)). Who names `debug` is told where it is
  ([qc/lua/told.qc](qc/lua/told.qc)); nobody else pays for that. What an operand at fault is called is worked out from its rows when that happens
  ([qc/lua/debug.qc](qc/lua/debug.qc)), for all that is there as rows: functions of a finished program aren't, and its messages say no name.
- The parser writes flat rows in one pass. A table has a list part and a layout; a map with many keys is a layout that has become a hash.
- The collector copies everything that is alive, or, in a heap of more than 2 MB, slides it together where it lies ([qc/rt/slide.qc](qc/rt/slide.qc)).

## Front-ends

A front-end gives three things: a reader that turns its source into rows, the operations that it has beyond the core ones as plain QC functions, and the names of its library as data. Mix, the
printers, heap and collector, throwing, default mode and finished programs are shared. WebAssembly is such a front-end ([qc/wasm](qc/wasm)): its functions become the same rows, its structs and
arrays live in the shared heap as one more kind.

## JavaScript

**One JavaScript, and it shares all it can.** It is the whole of ECMAScript on the rows, values, tables, collector, coroutines and compiler that Lua and WebAssembly use. What a
language does otherwise is data or one small function beside the shared one; `JS` is a fact that mix folds, so the other language pays nothing. Test262 says what is missing.

| what | where it stands, and where more of it goes |
|---|---|
| words, signs, letters, what the syntax is | [qc/js/grammar.qc](qc/js/grammar.qc), read by [qc/grammar](qc/grammar); Unicode as tables of ranges |
| what the syntax means, in rows | [qc/js/syntax.qc](qc/js/syntax.qc), on the functions of [qc/lua/parse.qc](qc/lua/parse.qc): one pass, no tree |
| when a function is read | [qc/js/unread.qc](qc/js/unread.qc): in a text over 16 KB at its first call, so a syntax error in its body is said then |
| operations on values | [qc/lua/rules.qc](qc/lua/rules.qc), what only JS does in [qc/js/number.qc](qc/js/number.qc) |
| objects, classes, arrays, Map and Set | tables and layouts of [qc/rt](qc/rt): a prototype is a metatable |
| generators, async functions | coroutines, [qc/lua/threads.qc](qc/lua/threads.qc) |
| errors, sorting, text and numbers | with those of Lua in [qc/lua](qc/lua) |
| typed arrays, ArrayBuffer, `WebAssembly` | memory and objects of [qc/wasm](qc/wasm), one kind of bytes outside the heap |
| the library | [qc/js/lib.qc](qc/js/lib.qc) |

`qc/js/import` is a second JavaScript that only interprets. It goes into the one above part by part: who adds what a part does there takes that part out here in the same commit. Nothing new goes
into it, and the suite refuses an import that grew. What is missing in the one is added to the one, and works in all three modes.

The one is the base: its values, objects, calls and speed stay, and a feature is reshaped until it fits them, never the other way round. A program that doesn't use a
feature doesn't pay for it, not in work, memory or start.

## Rules

- **DRY/SSOT:** each rule and each fact stands in one place, in the code and in what runs. No second form, no caches.
- **Make any problem we have a definition, which can be optimized by Futamura-like flow:** before something is solved by hand, write down what it means,
  its facts and its prices, and let mix or qx make the solution. A cheap probe comes first; what brings nothing isn't built.
- **mix improves itself, before anything is shipped and never at a run:** what it knows is data, lines of IDENTITIES and numbers. [qc/kit/find.qc](qc/kit/find.qc) finds new
  lines in what is left of the interpreter, [benches/improve.py](benches/improve.py) keeps what makes things cheaper and nothing wrong, until nothing is left.
- **Machines and systems don't touch each other:** the rules are the same for all. What was measured on one (page size, room of the heap, wide registers)
  is a fact in its own file in [qc/on](qc/on), and no other machine or system reads that file.
- **Less is more:** the smallest code that wins. A repair replaces code before it adds any; code that nobody can name a need for goes.
- Push often, with plain `git push`, only to `v2-minimal`, no force push. Run `sh tests/run.sh` before: it checks all that works so far, and what works only grows:
  the same results in all three modes, and the Jones test.
- No job runs longer than 60 seconds.
