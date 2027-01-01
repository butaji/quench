# Listed-layout index fact

`list-grows` keeps the current index without the `rarely` cold path only when
the value is a number or plain word and `F-INSIDE` proves the exact
`LISTED-INSIDE` layout. Every other value or layout still follows `rarely`.
The existing end, nil, flags, room and metatable checks are unchanged. This is
a general table-layout fact; it does not claim that an index or list length is
constant.

Astra measured the guard against `612b4e0c82`. Havlak work fell from
973,218,772 to 959,704,122 instructions (1.39%) and its AOT image grew from
345,712 to 345,904 bytes, under the 352,256-byte limit. `small-sets` fell from
8,795,340 to 8,635,778 instructions (1.81%); `short-lists` improved 0.24%.
`vector-append` rose by 200 instructions (0.007%). `depth-walk`, `heap-ring`,
`work-list`, `vector-growth`, DeltaBlue and CD were unchanged. QX and Quench
image sizes were unchanged.

The broader variants were rejected: removing `rarely` unconditionally failed
`heap-ring`; using only a plain-value fact failed an array-write default-mode
case; accepting any nonnegative `F-INSIDE` regressed `vector-growth` by 1.5%.
The retained condition uses the exact listed-layout marker and the value-kind
fact together. Revalidate against the combined hard work and operation gates.

On the merged 362e7d0687 source, an upstream follow-up removed this guard and
caused the default array-write operation to cross its 7.6M-instruction hard
regression cap at 8.4M. Restoring the exact listed-layout and value-kind guard
brought it to 7.4M (4.8 instructions per operation), below the hard cap; the
5.2M target remains open. The refreshed full suite on this tree passed its
hard operation checks along with the work and kept-goal checks.
