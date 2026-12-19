-- awfy primitive: x = x * 0.5 + 0.25: a float multiply-add (no integer operands)
local N = tonumber(arg and arg[1]) or 1000
local x = 1.0
for i = 1, N do
  x = x * 0.5 + 0.25
end
print(x)
