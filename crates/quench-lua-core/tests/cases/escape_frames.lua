-- An error raised three frames below a pcall, through functions that have no reset of their own.
local function leaf(n)
  if n > 2 then error("leaf " .. n, 0) end
  return n * 10
end
local function mid(n) local v = leaf(n); return v + 1 end
local function top(n) return mid(n) end
print(pcall(top, 1))
print(pcall(top, 5))

-- Early returns in nested ifs, with the rest of the body after them.
local function classify(n)
  if n < 0 then return "neg" end
  if n == 0 then return "zero" end
  local big = n > 100
  if big then return "big" else n = n + 1 end
  return "small " .. n
end
for _, v in ipairs({-3, 0, 7, 500}) do print(classify(v)) end

-- Both branches fall through into the rest.
local function both(c)
  local x
  if c then x = 1 else x = 2 end
  x = x * 3
  return x
end
print(both(true), both(false))

-- Returns from inside loops escape to the function's own result.
local function find(t, want)
  for i, v in ipairs(t) do
    if v == want then return i, "found" end
  end
  return nil, "missing"
end
print(find({5, 6, 7}, 6))
print(find({5, 6, 7}, 9))

local function nested_loops()
  for i = 1, 3 do
    while true do
      if i == 2 then return "stop at " .. i end
      break
    end
  end
  return "ran out"
end
print(nested_loops())

-- Falling off the end yields no values.
local function none() end
print(select("#", none()), select("#", (function(x) if x then return end end)(false)))

-- A return of a call's several results, from a branch.
local function pair() return 1, 2 end
local function forward(c)
  if c then return pair() end
  return "other"
end
print(forward(true))
print(forward(false))

-- Errors from inside a loop inside a function with an escaping return.
local function risky(t)
  for i = 1, #t do
    if t[i] < 0 then error("negative at " .. i, 0) end
  end
  return "fine"
end
print(pcall(risky, {1, 2, -3}))
print(pcall(risky, {1, 2}))
