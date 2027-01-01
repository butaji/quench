# Lua fill shortcut trial

A broad reuse of `lua-fill` in `filled-by` was rejected. The focused falsifier
is an eight-slot table filled from a sparse source containing only `a[2]`:

```lua
local n, a = 8, {}
a[2] = 2
local t = { n = n }
for j = 1, n do t[j] = a[j] end
for j = 1, n do assert(t[j] == a[j]) end
print(#t)
```

The copied values agree, but the stock path and the bulk-fill candidate can
choose different borders for `#t` (0 versus 2). That makes the shortcut unsafe
for exact behavior. The narrower trial excluded `COUNTED`, `READ-AT-LARGE`,
`META`, `ANY-KEY`, and tables with previous allocations/losses, then matched
256 sparse masks at eight slots. It saved 77,643 AOT instructions on DeltaBlue
1 1000 (13,273,456 to 13,195,813, 0.59%) but added 3,328 bytes (4,853,760 to
4,857,088). CD and Havlak were unchanged and had no matching fill loops.

The vector-growth probe uses a direct `{ n = ... }` table. AWFY Vector calls
`alloc_array(n)`, so the probe does not exercise the real helper path. No
production change was kept.
