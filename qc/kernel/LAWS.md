# The two laws of fast QC

1. **QC has no slow form.** Nothing in the QC language (surface forms, shared library words, kernel ops)
   is slow by design. A form whose cost grows where a constant-time design exists is replaced by that
   design and deleted, in the same commit, with no alias.
2. **qx refuses slow QC.** Every inefficiency qx's analysis can find in a QC program is a build error:
   no warnings, no exemption list, no override flag. When the analysis grows (types, binding times,
   escape, costs), the rules grow with it.

qx's own QC (the expansion, the grammars, infer, mix, check) is the first program that must pass.

## How a refusal looks

Every QC program qx builds passes `qc/kernel/slow.qc` before `surface.qc` expands it
(`src/bin/qx/dev/lua_kernel.rs`, `expand`). `slow.qc` checks itself the same way. A refusal names the
place, the rule, the function, what is slow and the fix:

```
qx: slow QC refused (qc/kernel/LAWS.md):
  qc/kernel/foo.qc:3: append-in-loop in squares: copies acc to append to its end in every pass, which is quadratic; fix: cons onto the front and reverse once at the end, or build it in a block
```

A rule reads the program's text only (one walk of it), and is switched on only once every QC program
in the tree passes it.

## Rules on

| Rule | What it refuses | Fast form |
|---|---|---|
| append-in-loop | A loop (a function that calls itself) passes on an append walk of its own parameter: `(loop ... (snoc acc x))`, `(loop ... (app acc ys))`. Each pass copies the accumulator. | Cons onto the front and reverse once at the end, or fill a block. |

## Rules next, in ICE order

Measured with `qx prof CMD ARGS...` (exact kernel instructions per QC function). In qx's own QC, list
searches over fixed tables are the largest cost (`assq` 24% of an expansion, `mem?` 18% of a parse),
then the collector.

| Rule | What it will refuse | Fast form | Answer |
|---|---|---|---|
| search-in-loop | A loop searches (`mem?`, `assq`, `len`, `nth`, `equal?`) a list it passes on unchanged: the same search in every pass. 37 sites in qx's QC today. | A shared hashed table and set in qc/kernel/lib; or search once before the loop. | qx error, then remove list-as-table words |
| fixed-table search | A search over a quoted list or a define of one (`(assq h forms)`, `(mem? s KEYWORDS)`), and `%eq?` chains over one variable against literals. | `case` on literal keys: one hash, a binary tree of int compares, one byte compare; folds away for a static key in mix. | language form, then qx error |
| repeated pure expression | The same pure expression twice with nothing it reads changed in between, or recomputed from loop-invariant parameters in every pass (`probe`: `(key-at b i)` twice, `(cap b)` each pass). | Bind it once with `let`; pass the invariant value on. | qx error |
| one-line helper calls | Calls of non-recursive one-expression functions (`int?`, `flt?`, `truthy?`, `cap`): ~20% of a Lua run. | Unfolded by the one shared unfold rule (mix's), so no such call survives. | by design |
| list walk by static index | Reaching a value by walking a list to a position known at compile time (`nth`, `kid`, `env-box`). | Blocks with fixed slots. | by design, then qx error |
| non-escaping allocation | Argument and result lists that never escape. | Lifetime in the type (infer.qc escape levels). | by design |
| static-key hash lookup | Fields and globals with a key known at compile time. | Shapes as a layout fact. | by design |

## Words to remove from QC (cost grows with data, a constant-time design exists)

By call sites in qc/kernel: `kid` 607, `nth` 121, `arg` 82, `len` 73 (lists), `mem?` 71, `app` 58,
`assoc` 24, `slen` 23 (a scan where `%byte-len` exists), `env-box` 17, `assq`/`pos` 3, `lib-entry` 2,
`join-text` 2 (quadratic). Each goes with its fast replacement in the same commit.
