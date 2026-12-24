# The laws of QC

1. **QC has no slow form.** Nothing in the QC language (surface forms, shared library words, kernel ops)
   is slow by design. A form whose cost grows where a constant-time design exists is replaced by that
   design and deleted, in the same commit, with no alias.
2. **qx refuses slow QC.** Every inefficiency qx's analysis can find in a QC program is a build error:
   no warnings, no exemption list, no override flag. When the analysis grows (types, binding times,
   escape, costs), the rules grow with it.
3. **qx refuses impure, untyped and broken QC the same way**, in every program and in every file given to
   it, inside the tree or outside.

qx's own QC (the expansion, the grammars, mix, check) is the first program that must pass.

## How a refusal looks

Every QC program qx builds passes `qc/kernel/slow.qc` before `surface.qc` expands it
(the qx driver, `qc/qx/main.qc`). `slow.qc` checks itself the same way. A refusal names the
place, the rule, the function, what is slow and the fix:

```
qx: slow QC refused (qc/kernel/LAWS.md):
  qc/kernel/foo.qc:3: append-in-loop in squares: copies acc to append to its end in every pass, which is quadratic; fix: cons onto the front and reverse once at the end, or build it in a block
```

`slow.qc` checks the KQ term of the program (its expansion), labeled by `facts.qc`: the let groups and the
node tables. It summarizes each function once (name, parameters, calls of itself, calls, tests). A rule is a row
over these summaries, so a new rule adds no walk. A rule is switched on only
once every QC program in the tree passes it. The check belongs to the build: qx keeps the hash of
(the rule files, table.qc, words.qc, facts.qc, slow.qc, the program's expansion) as a file in `target/qx-slow/` and skips programs that already passed.

## Facts stand where the thing is defined

A definition carries its own facts, so its name, parameters and layout are written once:

- `(define (f a b) (-> (A B) R) (changes a) body)`: the type of `f` and the parameters it writes to stand between its
  head and its body. A row on its own, `(sig f (-> (A B) R))`, is only for a name whose `define` is in another file
  that several programs share, or that is no function.
- `(data Def (Def (file str def-file) (size int)))`: a field may name its getter. `def-file` is defined by this row.

## Rules on

| Rule | What it refuses | Fast form |
|---|---|---|
| append-in-loop | A loop (a function that calls itself) passes on an append walk of its own parameter: `(loop ... (snoc acc x))`, `(loop ... (app acc ys))`. Each pass copies the accumulator. | Cons onto the front and reverse once at the end, or fill a block. |
| copy-in-loop | A loop passes on a joined or cut copy of its own text: `(loop ... (%symcat s x))`, `(loop ... (%slice s 1 n))`. Each pass copies the whole text. | Cons the parts and join them once at the end, or pass a position instead of a cut text. |
| search-in-loop | A loop searches (`mem?`, `assq`, `len`, `nth`) a list it passes on unchanged in every call of itself. Zips (two walked lists), structural compares and fixed-depth calls (a constant counter) are not counted. | Build a set or table once before the loop (`tbl-set-of`, `tbl-new` in lib/table.qc), or search once and pass on what you need. |
| fixed-table-search | A membership test (an `if`/`cond` test, through `not`/`and`/`or`) that searches a list fixed in the text: a quoted list or a define of one. | `case` on the literal keys: one hash, a binary tree of int compares, one byte compare; it folds away for a static key in mix. |
| bound-twice | A name bound twice in one let group. The top-level defines of all the files of one program are one group: a define in one file silently replaced one in another (def-consts broke Math and Number). | Rename one. |
| early-read | A value of a let group that reads a value of the group not bound yet (itself or a later one: `(let ((a (+ a 1))) ...)`), or calls a function of the group that reads a value of the group when called: functions see the group's values as nil until the group is done. | Bind it in an outer let, order the values, or pass the value in as an argument. |
| outside-write | A function that writes to something it didn't create: a top-level variable or table, directly or through a call that writes its argument. Filling a block the function made itself is fine. A top-level value that is a function writing to a block only it can see counts too, unless it only remembers its answers: `remember` in lib/table.qc, where the stored value is the function of the key it is stored under. Every one is refused, in every program and in qx's own tools. Not covered yet: the collector's own list of objects to finalize (gc-fin in heap.qc, 6 writes). | Take the value as a parameter and return the changed one, or make the block in the function that fills it. |
| copy-in-loop, own result | A function that joins or appends onto the result of its own call. Each return copies the whole result again. | Pass the result so far as a parameter and cons onto it, or cons the parts and join them once. |
| repeated-call | A call that walks a list or text, made twice with the same arguments. | Bind the result once with `let`. |
| same-in-every-pass | A loop makes a walking call whose arguments are the same in every pass. | Call it once before the loop and pass the result on. |
| never-ends | A function that calls itself with nothing changed, or on every path. | Give it a case that ends. |
| thrown-away | A value that is made and never read, by work without effects. The mark `(quote apart)` at the head of a function is read by the specializer: it keeps the function a call. | Use the value or leave the work out. |
| division-by-zero | A division by the literal 0. | Divide by something else. |
| arity, unbound | A call with the wrong number of arguments; a name bound nowhere. | Fix the call; define the name. |

## Forms refused

`surface.qc` refuses a form it can't read as a typed expression, and names the file and line:

| Refusal | What it refuses |
|---|---|
| malformed, not-a-list, not-a-name | A form with the wrong parts: an `if` without its else value, half a binding, a number where a name belongs. |
| no-body | A `fn`, `define`, `let` or `begin` with nothing to return. |
| no-else | A `cond` or `case` without `else`, so it has no value on some path. |
| after-else | A clause behind `else`, which can't run. |
| named-twice | A parameter, binding or `case` literal given twice. |

`set!`, `while`, `when` and `unless` are gone: a loop is a function that calls itself, and each `if` has both values.

## Not found yet

Each of these passes today. A rule for it goes on once the analysis can prove it:
an append hidden in two functions that call each other; exponential recursion such as a naive `fib`;
a signature that says `any`, or that names no function; an unused parameter; an int as the test of an `if`;
`%peek` and `%poke` at a wrong address.

## Rules next, in ICE order

Measured with `qx prof CMD ARGS...` (exact kernel instructions per QC function). In qx's own QC, list
searches over fixed tables are the largest cost (`assq` 24% of an expansion, `mem?` 18% of a parse),
then the collector.

| Rule | What it will refuse | Fast form | Answer |
|---|---|---|---|
| repeated pure operation | The same operation (not a call) twice with nothing it reads changed in between, or from loop-invariant parameters in every pass. | Bind it once with `let`; pass the invariant value on. | qx error |
| one-line helper calls | Calls of non-recursive one-expression functions (`int?`, `flt?`, `truthy?`, `cap`): ~20% of a Lua run. | `qc/kernel/unfold.qc` (landed, shared with mix): queens 11.0M to 10.1M instructions. One pass costs ~20M, so it runs at build time only. | by design |
| list walk by static index | Reaching a value by walking a list to a position known at compile time (`nth`, `kid`, `env-box`). | Blocks with fixed slots. | by design, then qx error |
| non-escaping allocation | Argument and result lists that never escape. | Site escape levels in the bta solver (LOCAL, RETURNED, CAPTURED, STORED); LOCAL sites become scalars. | by design |
| static-key hash lookup | Fields and globals with a key known at compile time. | Shapes as a layout fact. | by design |

## Landed fixes in qx's own QC (exact instructions)

surface.qc forms and ops in hashed tables (was `assq` over alists): parse js 01-arith 35.5M to 4.5M,
kq-js 01-arith 42.9M to 10.0M, kq-lua arith_bitwise 9.0M to 5.0M, parse lua havlak 17.9M to 15.4M.
Same terms byte for byte.

## Words removed

`slen` (a byte scan where `%byte-len` exists): Lua json 2,837M -> 170M kernel instructions (16.7x).

## Words to remove from QC (cost grows with data, a constant-time design exists)

By call sites in qc/kernel: `kid` 607, `nth` 121, `arg` 82, `len` 73 (lists), `mem?` 71, `app` 58,
`assoc` 24, `env-box` 17, `assq`/`pos` 3, `lib-entry` 2,
`join-text` 2 (quadratic). Each goes with its fast replacement in the same commit.

# Young and full collections: why the code is as it is

- `in-made?` (clif-ops.qc): A block made here with a known size: a slot below it needs no check.
- `unfill!` (clif-ops.qc): The first store to a slot of a block made just before takes the place of the store that emptied the slot, when nothing between them can see it.
- `fault!` (clif.qc): It never returns, so what is known of young blocks stays known.
- `gc-turn!` (clif.qc): A block made since the last call is young: writes to it need no barrier.
- `barrier!` (clif.qc): What the rare path needs goes through memory, so the common path moves no word into an argument register.
- `log-body` (clif.qc): HDR-YOUNG is the high half of a header without a mark; blocks past 2^24 words never match it and are told apart here. A marked object now holds V at the address AT: a small one goes to the log and loses its mark, of a large one the slot goes, when V is young. No log is needed when the next collection is a full one.
- `state-taken` (clif.qc): A word left here for a helper: the collector must not find it later.
- `log!` (clif.qc): A log longer than the young room (one slot written over and over) starts again, and the next collection is a full one, which needs no log.
- `gc-due` (heap.qc): What a finalizer can see is exact: when a young collection finds dead objects that have one, everything is collected first.
- `gc-find` (heap.qc): it takes no more of a hole than the room that is left: a taken hole counts as spent.
- `gc-big-room` (heap.qc): A very large object gets no room beside it: small objects that stay there would leave the hole too small for the next one.
- `gc-younger` (heap.qc): Both say whether the next collection is a full one with the room of a full one. That is so for a while, twice as long each time, after a young collection that did not pay. Full collections alone trace KEPT per ROOM; young ones trace what is new, once when it is young and again in the full collections its growth brings about: they pay when grown / spent < kept / (room + kept).
- `gc-free-words` (heap.qc): it asks its bound once per two words, because the scan is most of what a refill costs.
- `eq-rest` (clif-ops.qc): Of two objects whose second words are equal: a text's length, a wide integer's value, a pair's first.
- `eq-unlike` (clif-ops.qc): Of two words that are not both pointers and not the same: only floats can still be equal, 0 and -0.
- `text-guard` (clif-ops.qc): An op on text takes a sym. In a proven program that is a string or one of #t and #f, so the word's tag tells them apart.
- `cell-text!` (clif-text.qc): A cold block reaches the runtime's state through an address of its own. Cranelift rebuilds a constant where it is read, but not the second copy it makes when two branches read the same one: in a loop that copy holds a register through every round.
