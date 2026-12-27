require "tests.lib.rest" -- Shifts by any count, and int beside float, in code that runs often enough to be compiled.
local function shl(a, b) return a << b end
local function shr(a, b) return a >> b end
local function mixed(a, b) return a + b, a - b, a * b, a / b end
local function consts(a) return a + 1, a - 1, a * 3 end
local function check()
  assert(shl(1, 0) == 1 and shl(1, 62) == 4611686018427387904 and shl(1, 63) == math.mininteger and shl(1, 64) == 0 and shl(1, 200) == 0)
  assert(shl(-1, 4) == -16 and shl(256, -4) == 16 and shl(-1, -60) == 15 and shl(1, math.mininteger) == 0)
  assert(shr(-1, 0) == -1 and shr(-1, 1) == math.maxinteger and shr(-1, 63) == 1 and shr(-1, 64) == 0 and shr(-1, 100) == 0)
  assert(shr(1, -4) == 16 and shr(256, 4) == 16 and shr(5.0, 1) == 2 and shl(3, 2.0) == 12)
  local s, d, m, q = mixed(3, 0.5)
  assert(s == 3.5 and d == 2.5 and m == 1.5 and q == 6.0)
  s, d, m, q = mixed(0.5, 3)
  assert(s == 3.5 and d == -2.5 and m == 1.5 and math.type(m) == "float" and q == 0.5 / 3.0)
  s, d, m = mixed("2", 3)
  assert(s == 5 and d == -1 and m == 6 and math.type(s) == "integer")
  s, d, m = consts(0.5)
  assert(s == 1.5 and d == -0.5 and m == 1.5)
  assert(mixed(math.maxinteger, 1) == math.mininteger and mixed(2 ^ 53, 1) == 2 ^ 53)
end
for _ = 1, 5000 do check() end
assert(not pcall(shl, 1, 0.5) and not pcall(shl, {}, 1) and not pcall(mixed, {}, 1) and not pcall(consts, {}))
local v = setmetatable({}, {__add = function() return "add" end, __shl = function() return "shl" end, __mul = function() return "mul" end})
assert(v + 1 == "add" and 1 + v == "add" and v << 1 == "shl" and 2 * v == "mul" and v * 2.5 == "mul")
print("shifts ok")
