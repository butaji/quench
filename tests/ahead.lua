-- What is done ahead ends in the way of a call that gets several values. The way not taken gives no value.
local function two(a) return a, 2 end
os.clock(two(1))
-- The comparison yields a plain truth word. The loop writes through __newindex.
local sink = {}
local t = setmetatable({[1] = 1}, {__newindex = sink})
local calls = 0
local mt = {__eq = function() calls = calls + 1; return 0 end}
local x, y = setmetatable({}, mt), setmetatable({}, mt)
t[1] = 22
assert(t[1] == 22 and sink[1] == nil)
t[1] = nil
for i = 1, 2 do
  t[i] = i
  assert(sink[i] == i and t[i] == nil)
end
-- A metatable built before the loop can still run a method after it.
assert(not (x ~= y) and x == x and calls == 1)

-- Each name prefers the first slot. The second write can grow the pair.
local a, b = {left=0}, {right=0}
local function pair(x)
  local t = {left=x, right=x+1}
  return t.left + t.right
end
for i=1,100 do assert(pair(i)==2*i+1) end
-- A function made while the program runs that gives its arguments back.
local function rest(...) return ... end
assert((rest(7)) == 7 and (rest(8, 9)) == 8 and (rest()) == nil)

-- A boxed integer in a mixed array must still wrap as an integer.
local wide = {0x7fffffffffffffff, 1}
for i=1,2 do assert((wide[i]+1 < 0) == (i == 1)) end
