# Crypto

Encrypts and decrypts a text with RSA: long numbers of 28 bits a digit.

## Algorithms

| Algorithm | Where in the program | Primitive |
| --- | --- | --- |
| Long number times one digit, added to another | `am3`, most of the time | `big-multiply-add`, `carry` |
| Digits moved and shifted | `dlShiftTo`, `lShiftTo`, `rShiftTo`, `subTo` | no primitive yet |
| Quotient digit guessed with fractions | `divRemTo` | no primitive yet |

## Numbers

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

| Mode | Difference | State |
| --- | --- | --- |
| all | 28 bits times 28 bits don't fit an exact number of JavaScript, so the source multiplies halves: four products where C takes one | open: needs "two halves of one number" as a rule |
| aot, default | The digits of a list that grew by `a[i] =` have no known range, so each product is tested for its size and each sum for its form | open, next |
| no-jit | Literals after `&`, `>>` and `<<` had no step of their own: 38.3 to 35.5 ms | closed: steps.qc |
| no-jit | The step for multiply and add takes 43 instructions, 6 of them the range test | open |
