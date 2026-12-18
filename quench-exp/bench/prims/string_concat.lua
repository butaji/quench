-- awfy primitive: x = a .. b: concatenation of two short strings
local N = tonumber(arg and arg[1]) or 1000
local a, b = 'ab', 'cd' local x
for i = 1, N do
  x = a .. b
end
print(x)
