-- towers primitive: t[k] = v: a write of an array item by integer key
local N = tonumber(arg and arg[1]) or 1000
local t = {1, 2, 3} local k = 2
for i = 1, N do
  t[k] = i
end
print(t[2])
