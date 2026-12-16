local function counter()
  local n = 0
  return function() n = n + 1; return n end
end
local c1, c2 = counter(), counter()
print(c1(), c1(), c2())
local fs = {}
for i = 1, 3 do fs[i] = function() return i * 10 end end
print(fs[1](), fs[2](), fs[3]())
local shared = 0
local function inc() shared = shared + 1 end
local function get() return shared end
inc(); inc()
print(get(), shared)
local x = 1
local function outer()
  local x = 2
  local function inner() return x end
  x = 3
  return inner()
end
print(outer(), x)
