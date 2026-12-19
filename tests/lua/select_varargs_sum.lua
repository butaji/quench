local function sum(...)
  local s = 0
  for i = 1, select("#", ...) do s = s + (select(i, ...) or 0) end
  return s
end
print(sum(1, 2, nil, 4), sum())
local function last(...) local n = select("#", ...); return (select(n, ...)) end
print(last(1, 2, 3), last("a"))
