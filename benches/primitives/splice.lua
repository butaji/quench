local source = "0123456789abcdefghijklmnopqrstuvwxyz"
local lengths = {7, 8, 9, 15, 16, 17, 31, 32}
local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local n, start = lengths[(r & 7) + 1], r & 3
  local out = "item:" .. string.sub(source, start + 1, start + n)
  sum = sum + #out + string.byte(out, r % #out + 1)
end
print(sum)
