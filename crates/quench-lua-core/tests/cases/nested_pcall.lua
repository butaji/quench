local function leaf(n)
  if n < 0 then error("negative " .. n, 0) end
  return n + 1
end
local function mid(n) return leaf(n) * 10 end
local function top(n) return mid(n) + 100 end
print(pcall(top, 5))
print(pcall(top, -2))
local function deep(n)
  if n == 0 then error("bottom", 0) end
  return deep(n - 1) + 1
end
print(pcall(deep, 20))
print(pcall(function() return top(1) + leaf(-3) end))
local function loop(n)
  for i = 1, n do
    if i == 3 then return i * 10 end
  end
  return -1
end
print(loop(5), pcall(loop, 2))
