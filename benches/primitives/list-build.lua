local function make(length)
  if length == 0 then return nil end
  return {value = length, next = make(length - 1)}
end

local sum = 0
for r = 1, tonumber(arg[1]) do sum = sum + make(1000).value end
print(sum)
