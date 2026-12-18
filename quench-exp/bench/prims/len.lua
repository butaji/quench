-- awfy primitive: x = #t: the length operator on an array table
local N = tonumber(arg and arg[1]) or 1000
local t = {1, 2, 3} local x
for i = 1, N do
  x = #t
end
print(x)
