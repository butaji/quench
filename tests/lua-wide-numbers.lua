-- Numbers past 48 bits live on the heap: an old table that takes them must tell the collector, one that takes small numbers need not.
local kept = {}
for i = 1, 2000 do kept[i] = 0 end
local function fill(a, n, k) for i = 1, n do a[i] = i * k + 1 end end
local function junk(n) local t for i = 1, n do t = {i, i + 0.5} end return t end
for r = 1, 60 do
  local k = r % 2 == 0 and (1 << 50) + r or r
  fill(kept, 2000, k)
  junk(20000)
  for i = 1, 2000 do assert(kept[i] == i * k + 1) end
end
print("wide numbers kept")
