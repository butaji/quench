require "tests.lib.rest" -- A name that held a fraction once says nothing of its value here: whole numbers stay whole, also next to fractions
local x = { b = 0.5 }
local function mul(o, k) return o.b * k end
local function add(o, k) return k + o.b end
local function sub(o, k) return o.b - k end
local function div(o, k) return o.b / k end
local seen = setmetatable({}, { __mul = function(_, k) return math.type(k) end, __div = function(_, k) return math.type(k) end })
for _ = 1, 3000 do
  x.b = 0.5
  assert(mul(x, 3) == 1.5 and add(x, 3) == 3.5 and sub(x, 3) == -2.5 and div(x, 2) == 0.25)
  x.b = 2
  assert(tostring(mul(x, 3)) == "6" and tostring(add(x, 3)) == "5" and tostring(sub(x, 3)) == "-1" and tostring(div(x, 2)) == "1.0")
  x.b = "2"
  assert(tostring(mul(x, 3)) == "6" and tostring(add(x, 3)) == "5" and tostring(div(x, 2)) == "1.0")
  x.b = seen
  assert(mul(x, 3) == "integer" and div(x, 3) == "integer" and mul(x, 3.0) == "float")
end
print("lua whole times fraction ok")
