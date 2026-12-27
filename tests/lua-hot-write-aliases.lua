require "tests.lib.rest" -- a write at a place known only at run time may hit an item or a field that was read before
local function items (t, i, v)
  local a = t[1]
  if a == 1 then t[i] = v end
  local b = t[1]
  t[i] = v
  local c = t[1]
  return a, b, c, t[1] == v
end
local function kinds (t, i, v)
  local x = 0
  if math.type(t[1]) == "integer" then x = t[1] + 1; t[i] = v; x = x + t[1] end
  return x
end
local function field (t, k, v)
  local a = t.p
  t[k] = v
  local b = t.p
  t.p = a
  t[k] = v
  return a, b, t.p
end
local function swap (t, i, j)
  local x = t.v[i]; t.v[i] = t.v[j]; t.v[j] = x
  return t.v[1], #t.v
end
local out = {}
for n = 1, 3000000 do
  local r = table.concat({tostring(select(2, items({1, 2, 3}, n % 3 + 1, "s"))), tostring((select(3, items({1, 2, 3}, n % 3 + 1, 7)))),
    tostring(kinds({1, 2, 3}, n % 3 + 1, 0.5)), tostring(select(2, field({p = 1, q = 2}, n % 2 == 0 and "p" or "q", n % 5))),
    tostring((swap({v = {1, 2, 3}}, 1, n % 3 + 1)))}, " ")
  out[n % 30] = r
end
for n = 0, 29 do print(n, out[n]) end
