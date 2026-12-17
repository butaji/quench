-- Numeric for: int loops (dynamic start/step too), float loops, overflow-free counts.
local MAX = 9223372036854775807
local MIN = -9223372036854775807 - 1
local function count(a, b, c)
  local n = 0
  for i = a, b, c do n = n + 1 if n > 5 then break end end
  return n
end
local function sum(a, b, c)
  local s = 0
  for i = a, b, c do s = s + i end
  return s
end
print(count(MIN, MAX, MAX), count(MIN, MAX, 1 << 62), count(MAX, MIN, MIN))
print(count(MAX, MIN, -1), count(MIN, MIN + 2, 1), count(MAX - 2, MAX, 1))
print(count(MAX - 2, MAX, 2), count(MIN + 2, MIN, -1), count(MIN, MAX, MIN))
print(count(1, 2.5, 1), count(1, 0, 1), count(1.0, 3, 1), count(1, 3, 0.5))
print(count(-5, -1, 2), count(3, 1, 1), count(3, 1, -1), count(3, 1.5, -1))
print(count(1, 1e300, 2 ^ 62), count(0, -1e300, -1))
print(sum(1, 10, 3), sum(10, 1, -3), sum(5, 5, 1), sum(-3, 3, 2))
-- dynamic start and step (the loop's type is only known at run time)
local starts = {1, 2.0, -4, 0.5}
local steps = {1, 2, -1, 0.25}
for k = 1, 4 do
  local s, st = starts[k], steps[k]
  local n, last = 0, nil
  for i = s, 6, st do n = n + 1 last = i end
  print(tostring(s), tostring(st), n, tostring(last))
end
-- step zero and non-numeric bounds are errors
print((pcall(count, 1, 3, 0)))
print((pcall(count, 1, 3, 0.0)))
-- the loop variable is a fresh local each iteration, and assigning it does not change the count
local fns = {}
for i = 1, 3 do fns[#fns + 1] = function() return i end end
print(fns[1](), fns[2](), fns[3]())
local times = 0
for i = 1, 3 do i = i * 10 times = times + 1 end
print(times)
-- a dynamic start with an overflow-sized range
local lo = MIN
local hits = 0
for i = lo, MAX, MAX do hits = hits + 1 if hits == 3 then break end end
print(hits)
local outer = 0
for a = 1, 3 do
  for b = a, 3 do
    if b == 2 then break end
    outer = outer + 1
  end
end
print(outer)
