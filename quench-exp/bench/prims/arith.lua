-- towers primitive: 6 - a - b: integer subtraction from a constant
local N = tonumber(arg and arg[1]) or 1000
local a, b, x = 1, 2
for i = 1, N do
  x = 6 - a - b
end
print(x)
