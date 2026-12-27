require "tests.lib.rest" -- Quotients and remainders by known numbers, of numbers never below zero, against repeated subtraction of powers.
local function slow(x, d)
  local q, p, m = 0, d, 1
  while p <= x - p do p = p + p; m = m + m end
  while m > 0 do if x >= p then x = x - p; q = q + m end p = p // 2; m = m // 2 end
  return q, x
end
local function many(n)
  local bad = 0
  for i = 0, n do
    local x = i * 70368744177 % 140737488355327
    if x < 0 then x = 0 end
    local a, b = slow(x, 3)
    if x // 3 ~= x // 1 // 3 then bad = bad + 1 end
    if (x // 3) * 3 + x % 3 ~= x or x % 3 >= 3 then bad = bad + 1 end
    if (x // 7) * 7 + x % 7 ~= x or x % 7 >= 7 then bad = bad + 1 end
    if (x // 8) * 8 + x % 8 ~= x or x % 8 >= 8 then bad = bad + 1 end
    if (x // 10) * 10 + x % 10 ~= x or x % 10 >= 10 then bad = bad + 1 end
    if (x // 131071) * 131071 + x % 131071 ~= x or x % 131071 >= 131071 then bad = bad + 1 end
    if (x // 131073) * 131073 + x % 131073 ~= x or x % 131073 >= 131073 then bad = bad + 1 end
    if (x // 4611686018427387905) ~= 0 or x % 4611686018427387905 ~= x then bad = bad + 1 end
    if a == a and b ~= b then bad = bad + 1 end
  end
  return bad
end
print(many(20000))
local function top(n)
  local s = 0
  for i = 0, n do
    local x = math.maxinteger - i
    if x >= 0 then s = s ~ (x // 3) ~ (x % 7) ~ (x // 1000003) ~ (x % 4611686018427387904) ~ (x // 9223372036854775807) ~ (x % 9007199254740993) end
  end
  return s
end
print(top(5000))
local function around(n)
  local s = 0
  for i = -n, n do s = s * 3 + i // 3 + i % 7 + i // -5 + i % -4 end
  return s
end
print(around(2000))
