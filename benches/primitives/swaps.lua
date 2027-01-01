-- Permute: only the swaps of two elements of a list, one of them through a place that changes.
local v = {}
for i = 1, 8 do v[i] = i end
local function swap(i, j)
  local tmp = v[i]
  v[i] = v[j]
  v[j] = tmp
end
local sum = 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 7 do
    swap(8, i)
    swap(i, 8)
    swap(i, i + 1)
  end
  sum = sum + v[3]
end
print(sum)
