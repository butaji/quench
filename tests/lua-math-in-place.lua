require "tests.lib.rest" local sqrt, floor, abs, max, min = math.sqrt, math.floor, math.abs, math.max, math.min
local function each(n, x)
  local s = 0
  for i = 1, n do s = s + sqrt(x * x) + floor(x + 0.5) + abs(x - i) + max(x, i) - min(i, x) end
  return s
end
local s = 0
for k = 1, 60 do s = s + each(20000, k) end
assert(s == 24001343960, s)
local function pick(f, a, b, n) local r for _ = 1, n do r = f(a, b) end return r end
for _ = 1, 30 do
  assert(pick(max, 1, 2.5, 1000) == 2.5 and pick(min, 1, 2.5, 1000) == 1)
  assert(pick(max, 1, 0/0, 1000) == 1)
  assert(pick(floor, -2.5, nil, 1000) == -3 and math.type(pick(floor, 2.0, nil, 1000)) == "integer")
  assert(pick(abs, math.mininteger, nil, 1000) == math.mininteger)
end
local function wrong(f, v) local ok, e for i = 1, 3000 do ok, e = pcall(function() return f(i < 3000 and 1 or v, 1) end) end return ok, e end
for _, f in ipairs { sqrt, floor, abs, max } do
  local ok, e = wrong(f, {})
  assert(not ok and e:find("number", 1, true), e)
end
assert(select("#", max(1, 2)) == 1 and max(3, 9, 4) == 9 and min(3, 9) == 3 and sqrt("4") == 2.0)
local real = math.max
math.max = function() return "mine" end
local function named() local r for _ = 1, 50000 do r = math.max(1, 2) end return r end
assert(named() == "mine") math.max = real assert(named() == 2)
print("ok")
