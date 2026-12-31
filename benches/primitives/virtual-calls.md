# Virtual calls

The probe cycles 64 objects through four method bodies. The C baseline keeps
those objects in one array and dispatches on a compact tag with a closed
`switch`. This removes per-object allocation and an indirect function call.
It keeps the same four operations and output as the JS probe.

## Evidence

The switch and earlier heap plus function-pointer C versions both returned
`1`, `957`, `519`, and `549` at 0, 1, 7, and 100 rounds. Five paired GCC
`-O3 -march=x86-64-v3 -no-pie -ffp-contract=off -fwrapv` slope runs used
50,000 and 150,000 rounds, with mode order alternated. Median time was
1.55 ns per call for the indirect version and 0.83 ns per call for the
tagged switch. Callgrind counted 15.38 instructions per call for the indirect
version and 15.55 for the switch, so the faster C result is a timing result,
not an instruction-count reduction.

Current Linux run evidence from `benches/run.py --language js virtual-calls`
was 0.81 ns per call for C, 2.15 for AOT, 7.31 for default, and 31.55 for
no-JIT. `benches/round.py --language js --code virtual-calls` counted 15.55,
68.70, 363.66, and 684.83 instructions per call in the same modes. The
hot AOT path loads an object, reads its class layout, indexes the method row,
and checks the selected function identity before taking the specialized body.

## Dispatch fact check

`methods-behind` preserves a method row when every observed layout has a
nonzero entry. `behind-pair` only specializes the first three small behind
queries when at most two distinct method facts occur. Four distinct methods
miss that pair optimization but still keep the general per-layout row. The
emitted four-class AOT code contains the layout-indexed row lookup. Its
function-identity guard distinguishes different bodies, so dropping that
guard from this probe would be unsafe. No QC change was made.
