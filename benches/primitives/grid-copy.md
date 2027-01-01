# Two-field grid copy

`grid-copy.js` follows `lin_solve2`'s `a === 0 && c === 1` branch in the V8 Navier-Stokes source. It copies each interior cell from both source fields, then applies the corresponding boundary routine. The b=1 horizontal-side loop follows the source's observed control flow. Changing source cells keep repeated rounds observable; the final checksum includes both complete destination grids and their boundary cells. C and JS use the same flat 130 by 130 buffers and arithmetic.

On the pinned 8c Linux image, `python3 benches/round.py --code --language js grid-copy` matched C in AOT, default, and no-JIT. Instructions per copied cell, including amortized boundary work, were C 2.19, AOT 30.78, default 346.03, and no-JIT 207.45. The C control uses `restrict` pointers and per-row `memcpy`; the JS hot loop still performs checked list reads and stores for each source and destination element.

This isolates the two-field copy branch. It does not include the full velocity/density call sequence or benchmark setup and rendering work.

## Float-form guard trial

On 1176eb72ac, adding a `not (float? w)` guard to `in-its-form` preserved the signed-zero and special-value fixture in all three modes. With explicitly pinned Quench binaries, the grid-copy AOT cost fell from 30.78 to 28.77 instructions per step; C stayed 2.19, default 59.78, and no-JIT 205.26. Control SHA-256 `270f95cce908a8191c80ddbda23a7ae6f42a53e5b24364bef565a5e755d3dc6c` and candidate `f01927675fdfe8e8959fcc414c144773315d753e39895b206fd00d3e74afe7c4` are both 4,911,104 bytes. The generated Navier-Stokes AOT image for `bench/v8v7/navier-stokes.js` fell from 708,736 to 695,616 bytes under the same source and compiler pair. The guard was rejected on the merged 6c base: it passed the digit-shifts guard alone, as did the corrected `rest-away` path, but their combination measured 6,028,559 instructions against 5,580,876 (1.08x). The signed-zero fixture remains as semantic coverage.
