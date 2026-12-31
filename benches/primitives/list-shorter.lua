local function make(length)
  if length == 0 then return nil end
  return {value = length, next = make(length - 1)}
end

local function shorter(x, y)
  local a, b = x, y
  while b do
    if not a then return true end
    a = a.next
    b = b.next
  end
  return false
end

local x, y, sum = make(1000), make(1000), 0
for r = 1, tonumber(arg[1]) do
  if not shorter(x, y) then sum = sum + 1 end
end
print(sum)
