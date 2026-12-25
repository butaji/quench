# The two laws of fast QC

1. **QC has no slow form.** Nothing in the QC language (surface forms, shared library words, kernel ops)
   is slow by design. A form whose cost grows where a constant-time design exists is replaced by that
   design and deleted, in the same commit, with no alias.
2. **qx refuses slow QC.** Every inefficiency qx's analysis can find in a QC program is a build error:
   no warnings, no exemption list, no override flag. When the analysis grows (types, binding times,
   escape, costs), the rules grow with it.

qx's own QC (the expansion, the grammars, mix, check) is the first program that must pass.

## A front-end is pure, by type

A front-end turns a program's tree and scope into code. Its row in `qc/fronts.qc` says which of its types are `static`. A value of a static type has no type in specialized code, so a front-end that keeps one there cannot be compiled or run: `impure lua refused: ... ((%lift 0) cx-len Scope run-time "(%lift sc)")`.

- `static TYPE ...`: used up while the code is made. A value of unknown type is refused too, unless it can't be a list.
- `stored TYPE ...`: a record that keeps a program for its next compile. It may be stored whole.
- `asks FUNCTION ...`: makes the request for the next compile. Its body is not specialized code.

`qx show stages x.lua` lists the places. `qx show stage-types x.lua` requires all staged type and effect obligations to pass for both the run body and any unit compiler. QX requires the same evidence before compilation or execution. The checker returns a tagged report. A missing report, a malformed report or any remaining fault fails the check. A front-end without a `pure` row is refused. There is no limit and no switch.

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
(table.qc, words.qc, facts.qc, slow.qc, the program's expansion) as a file in `target/qx-slow/` and skips programs that already passed.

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

## Rules next, in ICE order

Measured with `qx prof CMD ARGS...` (exact kernel instructions per QC function). In qx's own QC, list
searches over fixed tables are the largest cost (`assq` 24% of an expansion, `mem?` 18% of a parse),
then the collector.

| Rule | What it will refuse | Fast form | Answer |
|---|---|---|---|
| repeated pure expression | The same pure expression twice with nothing it reads changed in between, or recomputed from loop-invariant parameters in every pass (`probe`: `(key-at b i)` twice, `(cap b)` each pass). | Bind it once with `let`; pass the invariant value on. | qx error |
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

## The printer takes typed values only

Every name that reaches the printer has a fact in the table the analysis made: a kind, and a range where the kind is an int. A name without one stops the compile with `(no-type NAME)` (`level-in`, `qc/kernel/qs-unit.qc`). There is no default to fall back to.

- "No fact" and "never has a value" are two things. A value that comes after a call that never returns has the kind 0 and is written down as such.
- What the program is given from outside, is typed when it is asked for: a free name and a parameter of a function without a name (what `judged-names` leaves out), by the mark in its name or as any value.
- Code the facts prove dead is not printed (`living`): a function nobody calls, a branch nobody takes, whatever follows a call that never returns. The call itself stays a call and never becomes a jump: `1 + f(n)` without an end has to run out of stack, not loop.

## Equal versions are one version

The analysis can make two versions of a function that differ in nothing but their number. `merged.qc` joins them and numbers what is left. The recipe for a whole program says for each function number what its parameters are made of (`param-shapes`), so there two versions with the same code can still differ, and numbers have to stay: that recipe is not joined.

## A function in a slot that never changes is called by its name

`fixed.qc` replaces a load from a slot by the function's name when the slot is stored once, before every load, in a block no unknown code sees. A store no later load can read is dropped, so a slot cleared at the end of its scope is still a slot stored once. `handed.qc` does the same for a function handed to a callee that only calls it or passes it to itself in the same place: the callee gets a copy that names it. A callee that hands functions on itself is left alone, which is what ends the work.
