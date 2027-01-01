# Inherited method call

`inherited-call` follows a 61-node link cycle for 64 virtual calls per round.
Instances belong to two subclasses that share the same base method. The link
stride is 17, so subclasses are mixed along the executed cycle. C follows the
same links directly. After `R` rounds all versions print
`1 + (51 * R mod 61)`.

The probe models the shared lookup path used by DeltaBlue's inherited
constraint methods and Richards' inherited task-state methods. It isolates the
lookup and receiver path; it does not replay either whole algorithm.

## Measured instructions

On the pinned Linux x86-64 735eafb0 build, `round.py --rounds 100` compares
100 and 300 rounds. Per link call:

| Source | C | AOT | Default | No-JIT |
| --- | ---: | ---: | ---: | ---: |
| Lua baseline | 2.08 | 17.98 | 288.09 | 291.13 |
| JS baseline | 2.08 | 6.06 | 278.13 | 246.79 |

Baseline QX / Quench SHA-256: `5481a0d5679de2b6dd094602d6c43be3d6cb148ef70e31ac2c337449c16a4253` /
`d088c9ccaebd2f57d378aa28f0f2d1c77cd2f843cd0f3524fe096584fb645db7`.

Validation: `tests/answers.py target/quench` passed for 113 primitive programs
in no-JIT, default, and AOT at 1, 3, and 40 rounds. `round.py` also checked both
new probes against C at 100 and 300 rounds. The separate `class-miss.md` note
records a measured shared QC continuation trial.
