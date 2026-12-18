-- awfy primitive: {a = i, b = i, c = i, d = i}: a four-field table constructor (allocation)
local N = tonumber(arg and arg[1]) or 1000
local x
for i = 1, N do
  x = {a = i, b = i, c = i, d = i}
end
print(x.a)
