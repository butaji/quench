-- Each choice fills one column and shifts the attacked diagonals one row.
local band, bor, bnot, lshift, rshift
if bit then
  band, bor, bnot, lshift, rshift = bit.band, bit.bor, bit.bnot, bit.lshift, bit.rshift
else
  band = load("--[[band]] return function (a, b) return a & b end")()
  bor = load("--[[bor]] return function (a, b) return a | b end")()
  bnot = load("--[[bnot]] return function (a) return ~a end")()
  lshift = load("--[[lshift]] return function (a, b) return a << b end")()
  rshift = load("--[[rshift]] return function (a, b) return a >> b end")()
end

local function search(columns, left, right)
  if columns == 255 then return 1 end
  local free = band(255, bnot(bor(bor(columns, left), right)))
  local count = 0
  while free ~= 0 do
    local bit = band(free, -free)
    free = free - bit
    count = count + search(bor(columns, bit), lshift(bor(left, bit), 1), rshift(bor(right, bit), 1))
  end
  return count
end

local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local first = lshift(1, r % 8)
  sum = sum + search(first, lshift(first, 1), rshift(first, 1))
end
print(sum)
