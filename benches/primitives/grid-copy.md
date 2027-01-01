# Two-field grid copy

`grid-copy.js` follows `lin_solve2`'s `a === 0 && c === 1` branch in the V8 Navier-Stokes source. It copies each interior cell from both source fields, then applies the corresponding boundary routine. The b=1 horizontal-side loop follows the source's observed control flow. Changing source cells keep repeated rounds observable; the final checksum includes both complete destination grids and their boundary cells. C and JS use the same flat 130 by 130 buffers and arithmetic.

On the pinned 8c Linux image, `python3 benches/round.py --code --language js grid-copy` matched C in AOT, default, and no-JIT. Instructions per copied cell, including amortized boundary work, were C 2.19, AOT 30.78, default 346.03, and no-JIT 207.45. The C control uses `restrict` pointers and per-row `memcpy`; the JS hot loop still performs checked list reads and stores for each source and destination element.

This isolates the two-field copy branch. It does not include the full velocity/density call sequence or benchmark setup and rendering work.
