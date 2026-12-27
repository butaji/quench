require "tests.lib.rest" local A = {} A.__index = A function A:hi() return "A" end function A:who() return "whoA" end
local B = setmetatable({}, {__index = A}) B.__index = B function B:hi() return "B" end
local C = setmetatable({}, {__index = B}) C.__index = C
local by_name = setmetatable({}, {__index = function(t, k) return function() return "fn " .. k end end})
local own = {hi = function() return "own" end}
local objs = {setmetatable({}, A), setmetatable({}, B), setmetatable({}, C), setmetatable({v = 1}, C), own, by_name}
local none = {setmetatable({x = 1}, {}), {}, "s"}
local function hi(o) return o:hi() end
local function who(o) return o:who() end
for _ = 1, 3 do
  local got = {}
  for i, o in ipairs(objs) do got[i] = hi(o) end
  assert(table.concat(got, " ") == "A B B B own fn hi")
  for _, o in ipairs(none) do
    local ok, e = pcall(hi, o)
    assert(not ok and e:find("attempt to call a nil value (method 'hi')", 1, true))
  end
  assert(not pcall(who, own))
end
local o = objs[3]
for _ = 1, 3 do assert(who(o) == "whoA") end
A.who = function() return "new" end assert(who(o) == "new")
C.who = function() return "C" end assert(who(o) == "C")
C.who = nil assert(who(o) == "new")
getmetatable(C).__index = {who = function() return "other" end} assert(who(o) == "other")
setmetatable(o, {}) assert(not pcall(who, o)) assert(not pcall(who, o))
setmetatable(o, A) assert(who(o) == "new")
o.who = function() return "mine" end assert(who(o) == "mine")
o.who = nil assert(who(o) == "new")
print("method checks passed")
