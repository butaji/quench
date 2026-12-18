-- A return from a while loop, with the loop assigning outer locals and a break in the same body.
local function scan(t, want)
  local i, seen = 0, 0
  while i < #t do
    i = i + 1
    seen = seen + 1
    if t[i] == 99 then break end
    if t[i] == want then return "found", i, seen end
  end
  return "missing", i, seen
end
print(scan({1, 2, 3}, 2))
print(scan({1, 99, 3}, 3))
print(scan({4, 5}, 9))

-- A return from a loop nested in a loop: the outer loop propagates the inner loop's status.
local function grid(n, target)
  for r = 1, n do
    for c = 1, n do
      if r * c == target then return r, c end
    end
  end
  return 0, 0
end
print(grid(4, 6))
print(grid(3, 100))

-- A repeat loop whose body returns on a condition; its state is read after the loop.
local function countdown(n)
  local k = n
  repeat
    k = k - 1
    if k == 2 then return "two", k end
  until k <= 0
  return "done", k
end
print(countdown(5))
print(countdown(1))

-- A return from a loop inside a branch that also falls through to later statements.
local function pick(xs)
  local total = 0
  if #xs > 0 then
    for _, v in ipairs(xs) do
      total = total + v
    end
    for i = 1, #xs do
      if xs[i] < 0 then return "negative", i end
    end
  end
  return "sum", total
end
print(pick({}))
print(pick({1, 2, 3}))
print(pick({1, -2, 3}))

-- A numeric for with a return and an error raised after it under pcall.
local function first_over(limit)
  for i = 1, 10 do
    if i * i > limit then return i end
  end
  error("no square over " .. limit, 0)
end
print(first_over(10))
print(pcall(first_over, 1000))
