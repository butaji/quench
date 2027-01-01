# Class mode selector

`B-CLASSES` and `OF-ROW` both used `-524288`. In `mix.qc`, `form-answer`
handles `OF-ROW` before it handles default block selectors. An open-image
query for `B-CLASSES` therefore returned the row answer, so `block-on
B-CLASSES` folded false. That removed class tracking from open interpreter
helpers; the closed AOT paths were unaffected.

The selector definitions now share one source in `qx/blocks.qc`: `OF-ROW` is
twice `B-TOLD`, and `B-CLASSES` is twice `OF-ROW`. The existing block keys
remain negative powers of two, and no block key shares the row selector.
`core/run.qc` uses the common `OF-ROW` definition. The Jones checks exercise
the open default, finished-program policy, and `aot-blocks` distinction by
name.

## Measured evidence

Fresh QX/Quench parity builds on 2c96743e18 produced QX
`5377bdcec87e4b9f53524c9378074040dec6dcfe5b7e9243c37e7e10833e2061` and
Quench `4051b59dce5f688e896375d431d3983fa57281933de2788547f2b72ba9f220db`
(12,079,104 bytes). The B-CLASSES correction has the same image hash as the
literal `-1048576` trial. The previous collision image was
`1aadc83d3543bece0ab9112c58363424d9930717c19d30921e04c6da09192207`.

The collision was corrected upstream in c8b3cd6a2f. The shared selector
definitions and Jones assertions here make the reservation explicit and guard
against another alias. On the 2c96743e18 trial, the receiver-call probe’s
default/no-JIT slope dropped from 909.28/881.70 to
285.28/257.70 instructions per call. AOT stayed at 31.31. Fixed-work counters
also fell for JS Richards (47.61M to 21.94M default, 45.86M to 20.16M no-JIT),
Lua Richards (425.81M to 225.14M default, 466.25M to 126.13M no-JIT), and JS
DeltaBlue (111.00M to 42.40M default, 107.77M to 39.29M no-JIT). These are
instruction reductions, not gate passes. No-JIT RSS still misses the current
limits for JS Richards (780 vs 777 KiB), JS DeltaBlue (1076 vs 858 KiB), and
Lua Richards (1504 vs 1381 KiB).

The open `WRITTEN` control returned `109544237` and exited 0. Removing its
`program-sited` guard made it exit 139. The semantic controls in
`tests/references.js` and `tests/receiver.js` cover strict, loose and global
receiver behavior. `tests/methods.js` covers warmed method replacement,
another receiver and restoration. Node, default, no-JIT and AOT match the
expected method output.
