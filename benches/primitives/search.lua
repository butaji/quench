-- Each choice fills one column and shifts the attacked diagonals one row.
local function search(columns, left, right)
  if columns == 255 then return 1 end
  local free = 255 & ~(columns | left | right)
  local count = 0
  while free ~= 0 do
    local bit = free & -free
    free = free - bit
    count = count + search(columns | bit, (left | bit) << 1, (right | bit) >> 1)
  end
  return count
end

local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local first = 1 << (r % 8)
  sum = sum + search(first, first << 1, first >> 1)
end
print(sum)
