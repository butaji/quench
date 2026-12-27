assert(arg[0]:match("aot%.lua$") and arg[1] == "x.img" and arg[2] == "two words" and #arg == 2)
local ok, e = pcall(function() local t = nil; return t.x end)
assert(not ok and e:find("aot.lua:2:", 1, true), e)
assert(load("return 6 * 7")() == 42)
local t = setmetatable({}, { __index = function(_, k) return k * 2 end })
t[1] = 5
assert(t[1] + t[4] == 13)
local function mark(a, from, step, last)
  local k = from
  while k <= last do a[k - 1] = false; k = k + step end
  return k
end
local function filled(n) local a = {}; for i = 1, n do a[i] = true end; return a end
local function sum(a, n) local c = 0; for i = 1, n do if a[i] then c = c + 1 end end; return c end
local a = filled(100)
assert(mark(a, 4, 2, 101) == 102 and sum(a, 100) == 51 and #a == 100)
local grown = filled(10)
assert(mark(grown, 4, 1, 21) == 22 and #grown == 20 and grown[3] == false and grown[20] == false)
local far = filled(10)
assert(mark(far, 4, 7, 40) == 46 and far[10] == false and far[17] == false and far[38] == false and #far == 10)
assert(mark(filled(10), 4, 2, 9.5) == 10 and mark(filled(10), 4.0, 2, 9) == 10.0)
local below = filled(4)
assert(mark(below, -3, 1, 3) == 4 and below[-4] == false and below[0] == false and below[2] == false and below[3] == true)
local hits = 0
local meta = setmetatable({}, { __newindex = function(t, k, v) hits = hits + 1; rawset(t, k, v) end })
mark(meta, 2, 1, 6)
assert(hits == 5 and rawget(meta, 5) == false)
local late, seen = filled(3), 0
local function swap(t, k) if k == 5 then setmetatable(t, { __newindex = function() seen = seen + 1 end }) end end
for k = 1, 8 do late[k] = false; swap(late, k) end
assert(seen == 3 and #late == 5)
local self = {}
for i = 1, 5 do self[i] = self end
for i = 1, 5 do self[i][i] = false end
assert(self[1] == false and self[2] == false and self[5] == false and not pcall(mark, 5, 2, 1, 3))
local n = #arg[2]
-- Carry wide integers unchanged through a loop, then use both as numbers and table values.
local function carry(k, x, y)
  while k > 0 do x, y, k = y, x, k - 1 end
  return {x, y, x + y}
end
local wide = carry(n, 140737488355328 + n, -140737488355329)
assert(wide[1] == -140737488355329 and wide[2] == 140737488355337 and wide[3] == 8)
assert(tostring(n / 7) == "1.2857142857143" and tostring(n + 0.99999999999999) == "10.0")
-- Look up both a captured closure and a library function after the image has moved.
local callbacks = { [arg[1]] = function(i) return arg[i] .. n end, [arg[2]] = string.upper }
collectgarbage("collect")
assert(callbacks["x.img"](2) == "two words9" and callbacks["two words"](arg[1]) == "X.IMG")
print("aot lua ok")
