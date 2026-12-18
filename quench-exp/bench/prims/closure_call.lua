-- awfy primitive: x = f(i): a call of a local closure value with one argument and one result
local N = tonumber(arg and arg[1]) or 1000
local f = function (a) return a end
local x
for i = 1, N do
  x = f(i)
end
print(x)
