local list, count

local function swap(i, j)
  local kept = list[i]
  list[i] = list[j]
  list[j] = kept
end

local function perm(n)
  count = count + 1
  if n ~= 0 then
    local m = n - 1
    perm(m)
    for i = m, 0, -1 do
      swap(n, i + 1)
      perm(m)
      swap(n, i + 1)
    end
  end
end

local sum = 0
for r = 1, tonumber(arg[1]) do
  count = 0
  list = {0, 0, 0, 0, 0, 0}
  perm(6)
  sum = sum + count
end
print(sum)
