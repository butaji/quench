# Scalar impulse probe

This NBody probe applies eight directed impulses around a nine-slot ring,
with slot 9 aliasing slot 1. Each edge updates both velocities, so the unit is
eight edges and sixteen velocity writes per sweep. It keeps the position,
mass, and magnitude arithmetic dyadic and the order identical in the C and Lua
versions.

For edge `i → j` with weight `512*v`, the change is `-9*(i-j)^2`. The seven
neighbors and the wrap edge `8 → 1` therefore subtract 504 per sweep from the
initial checksum 7104. Both implementations print the same results at 0, 1,
7, and 100 sweeps: `7104`, `6600`, `3576`, and `-43296`.

On the pinned 7abd image (`91502fe4ca23c5e252104cb59807f7a38bb7826075ba0c64eb6a050be7a085a8`),
`python3 benches/round.py --code --language lua --rounds 1000 --quench
/workspace/quench/target/quench scalar-impulse` matched answers at 1000 and
3000 sweeps in C and all Quench modes. Callgrind slopes per edge were:

| Mode | Instructions per edge |
|---|---:|
| Optimized C | 2.38 |
| AOT | 16.25 |
| Default | 63.94 |
| No-JIT | 249.25 |

The C compiler unrolls the eight fixed edges and keeps the body fields in
registers. The generated Quench body still has checked table access and field
loads/stores for each edge, so the comparison shows a large gap but does not
identify a safe shared fact by itself.

The same pinned release's full NBody board results were no-JIT runtime ratio
0.5066, default 0.4913, and AOT 0.8809 against the recorded C++ reference.
This keeps the probe next to a real workload measurement; it is not a score
replacement for the full NBody program.
