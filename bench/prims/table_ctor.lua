-- towers primitive: {size = i, next = nil}: a two-field table constructor (allocation)
local N = tonumber(arg and arg[1]) or 1000
local t
for i = 1, N do
  t = {size = i, next = nil}
end
print(t.size)
