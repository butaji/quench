-- Locals assigned in loops and branches flow through the loop state.
local function sum_until(limit)
  local total, n = 0, 0
  while true do
    n = n + 1
    if n > limit then break end
    total = total + n
  end
  return total, n
end
print(sum_until(10))

local function first_over(xs, bound)
  local idx, found = 0, nil
  for i = 1, #xs do
    idx = i
    if xs[i] > bound then
      found = xs[i]
      break
    end
  end
  return idx, found
end
print(first_over({3, 8, 1, 9}, 5))
print(first_over({1, 2}, 5))

local function early(xs)
  local count = 0
  for _, v in ipairs(xs) do
    count = count + 1
    if v == 0 then return count, "zero" end
  end
  return count, "none"
end
print(early({4, 0, 2}))
print(early({4, 2}))

local evens, odds = 0, 0
for i = 1, 9 do
  if i % 2 == 0 then evens = evens + 1 else odds = odds + 1 end
end
print(evens, odds)

local k, steps = 1, 0
repeat
  k = k * 2
  steps = steps + 1
until k > 100
print(k, steps)

local acc = 0
do
  acc = acc + 5
end
print(acc)

local seen = {}
local last = nil
for _, w in ipairs({"a", "bb", "ccc"}) do
  last = w
  seen[#seen + 1] = #w
end
print(last, seen[1], seen[2], seen[3])

-- A captured local stays a cell, shared with the closure.
local counter = 0
local function bump() counter = counter + 1 end
for _ = 1, 3 do bump() end
print(counter)

-- Nested loops: the inner loop assigns an outer loop's local.
local pairs_count, cells = 0, 0
for i = 1, 3 do
  local j = 0
  while j < i do
    j = j + 1
    cells = cells + 1
  end
  pairs_count = pairs_count + j
end
print(pairs_count, cells)

-- A function declaration rebinds a plain local.
local helper = nil
function helper() return "ok" end
print(helper())

local n = 0
while n < 3 do
  n = n + 1
  local shadow = n * 10
  if shadow == 20 then n = n + 100 end
end
print(n)
