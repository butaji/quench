# Storage leaf sizes and eager small sets

These probes measure two allocation paths that the existing fixed-tree and
lazy-set controls leave out. `leaf-sizes` allocates the 4,096 leaf tables in a
Storage tree, using the stock SOM 16-bit generator (`seed = 74755`, then
`(seed * 1309 + 13849) mod 65536`, size `seed mod 10 + 1`). It retains each
`{n = size}` until summing all sizes and includes the final seed in the printed
checksum. The C control stores typed `Leaf` records in one fixed array and uses
a compiler memory barrier after reading them.

`small-sets-eager` follows the stock SOM `Set.new()` path: its `Vector.new(10)`
allocates an array with an `n` field before the Set is placed in `sets`. Each
round first publishes 100 empty sets, then adds the same four values as the
existing lazy `small-sets` probe. Its step is one attempted `Set:add`, so the
per-step figures are directly comparable. Both C programs share the same set
record and `add` function in `small-sets-shared.h`.

## Measurements

Pinned release source: `1176eb72ac`. QX image SHA-256
`8a5ec7f3c0c90f63e561c4e460a7203d203b0c69c3f04531b4d231555751a4c0`;
Quench image SHA-256
`270f95cce908a8191c80ddbda23a7ae6f42a53e5b24364bef565a5e755d3dc6c`.
`benches/round.py --rounds 100` compares 100 and 300 repetitions, with the
normal Callgrind slope divided by the inventory step. All three Quench modes,
C, and LuaJIT printed matching answers at one repetition; the round harness
also checked 100/300 answers across each applicable language mode.

| Probe | C | AOT | Default | No-JIT | Unit |
| --- | ---: | ---: | ---: | ---: | --- |
| `leaf-sizes` | 16.13 | 44.43 | 197.52 | 459.91 | one leaf record |
| `small-sets-eager` | 10.15 | 205.30 | 1041.48 | 1588.04 | one attempted put |
| `small-sets` (lazy control) | 5.02 | 180.16 | 1198.65 | 1456.56 | one attempted put |

Eager creation costs more AOT and no-JIT instructions than the lazy control in
this probe, while default mode is lower. The results preserve the difference
between allocating the ten-slot vector before publication and allocating it
on the first append; they do not establish one construction order as globally
faster.

Reproduce with:

```sh
PATH=/tmp/vg-trixie/usr/bin:$PATH VALGRIND_LIB=/tmp/vg-trixie/usr/libexec/valgrind \
  python3 benches/round.py --rounds 100 leaf-sizes small-sets-eager small-sets
```
