# Crypto

Encrypts and decrypts a text with RSA: long numbers of 28 bits a digit.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Long number times one digit, added to another | `am3`, most of the time | `big-multiply-add`, `carry` |
| Digits moved and shifted | `dlShiftTo`, `lShiftTo`, `rShiftTo`, `subTo` | `digit-shifts` (the three shifts) |
| Quotient digit of Montgomery's reduce, with `am`, most of the time | `montReduce` | `quotient-digit` |
| Quotient digit guessed with fractions | `divRemTo` | `quotient-guess` |
| Long number less another | `subTo` | `digit-subtract` |

## Numbers

Current Linux gate cost ratios are in [the JavaScript section of RICE](../RICE.md#javascript-per-workload-gate-cost-ratios). The table below is historical.

<!-- numbers -->
System: linux-x86_64. A goal that is met has a +.

| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.25x, aot 0.75x |
| --- | --- | --- | --- | --- | --- | --- |
| no-jit | QuickJS, Node and Bun without JIT | 35.4 / 59.0 | 1.67 - | 0.45 + | 1104 / 3548 | 0.31 - |
| default | Node, Bun | 21.3 / 13.2 | 0.62 - | 0.31 + | 2772 / 23016 | 0.12 + |
| aot | C++ -O3, Bun compiled ahead | 125.9 / 11.8 | 0.09 - | 0.14 + | 1124 / 3852 | 0.29 + |

| Primitive, ns per step | C | aot | default | no-jit | Bun | aot / C |
| --- | --- | --- | --- | --- | --- | --- |
| `big-multiply-add` | 0.56 | 4.31 | 3.72 | 32.56 | 1.91 | 7.7 |
| `carry` | 0.41 | 3.56 | 1.69 | 9.31 | 0.86 | 8.7 |
<!-- end -->

## Differences to the best version

The hottest loop beside the best by hand, each extra instruction with its cause: [crypto-loop.md](crypto-loop.md).

| Mode | Difference | State |
| --- | --- | --- |
| all | 28 bits times 28 bits don't fit an exact number of JavaScript, so the source multiplies halves: four products where C takes one | open: needs "two halves of one number" as a rule |
| aot, default | The digits of a list that grew by `a[i] =` have no known range, so each product is tested for its size and each sum for its form | open, next |
| aot, default | A product of whole numbers that is 0 was tested for -0, which only a fraction can be, so every product could have two forms and all behind it asked again. Operations on bits, and sums with what is never -0, don't hear that sign | closed: `js-product`, `unsigned-nought?` in syntax.qc: 123.9 to 89.2 M instructions, 64 to 42 ms for eight runs |
| no-jit | Literals after `&`, `>>` and `<<` had no step of their own: 38.3 to 35.5 ms | closed: steps.qc |
| no-jit | The step for multiply and add takes 43 instructions, 6 of them the range test | open |

## Source and hot path

V8 7.0.276.38 `benchmarks/crypto.js` registers `encrypt` and `decrypt`, using `RSAKey` and the bundled BigInteger implementation. Core operations include limb multiplication and squaring, division and reduction, and modular exponentiation. Decrypt also verifies the plaintext.

## Candidate native shape

Use fixed-width unsigned limb loops with explicit carry and borrow. Fuse multiply-accumulate where bounds permit. Keep generic BigInteger behavior when widths or signs are not proven. This is ordinary benchmark execution and implementation analysis, with no cryptanalytic claims.

## QC facts to establish

- Limb radix and unsigned ranges
- Loop trip counts and carry maximum
- Fixed key widths
- Aliasing of source and destination limbs

The [carry probe](../../benches/primitives/carry.js) measures 64 multiply/carry steps. Its pending facts are unsigned 16-bit limbs and bounded carry and product. It omits multi-limb reduction and exponentiation, so it cannot justify a whole-RSA rewrite.

## Linux baseline

At `845d5c54cb`, `python3 bench/v8v7.py /tmp/v8v7 crypto` passed no-JIT, default, and AOT checks against Node. Single-run times were 132.24, 58.67, and 7.62 ms. AOT build time was 2.274 s. These are diagnostics, not an optimality result.
