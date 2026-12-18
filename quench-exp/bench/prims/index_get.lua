-- towers primitive: x = t[k]: a read of an array item by integer key
local N = tonumber(arg and arg[1]) or 1000
local t = {1, 2, 3} local x local k = 2
for i = 1, N do
  x = t[k]
end
print(x)
