-- awfy primitive: x = a and b or c: boolean and/or over locals, no branch statement
local N = tonumber(arg and arg[1]) or 1000
local a, b, c = true, false, 3
local x
for i = 1, N do
  x = a and b or c
end
print(x)
