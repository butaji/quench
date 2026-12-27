require "tests.lib.rest" -- A constant right operand still permits coercions and metamethods on the left.
local calls = 0
local function fallback(_, b) calls = calls + 1; return b end
local obj = setmetatable({}, {__add=fallback, __mul=fallback, __sub=fallback})
local function expr(x) return x + 2, x - 3, x * 4 end
local a, b, c = expr(obj)
assert(a == 2 and b == 3 and c == 4 and calls == 3)
a, b, c = expr("3")
assert(a == 5 and b == 0 and c == 12)
a, b, c = expr(1.25)
assert(a == 3.25 and b == -1.75 and c == 5)
assert(math.maxinteger + 1 == math.mininteger)
local t = {}
t[3] = false
t[1] = true
t[2] = false
assert(#t == 3 and t[3] == false)
t[3] = nil
assert(#t == 2)
t[3.0] = 42
assert(t[3] == 42)
local writes = {}
setmetatable(t, {__newindex=writes})
t[4] = false
t[1] = 5
assert(t[1] == 5 and t[4] == nil and writes[4] == false)
setmetatable(t, nil)
t[4] = false
assert(t[4] == false and #t == 4)
local i = 0
for j = 1, 100 do
    if j == 8 then break end
    i = i + j
end
assert(i == 28)
print("Lua sites ok")
local ok, message = pcall(nil)
assert(not ok and message == "attempt to call a nil value", message)
assert(select(2, pcall(tostring)) == "bad argument #1 to 'tostring' (value expected)")
do
  local closed
  do local c <close> = setmetatable({}, {__close = function() closed = true end}) end
  assert(closed)
end
