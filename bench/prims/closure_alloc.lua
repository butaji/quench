-- awfy primitive: f = function (e) return e == i end: allocation of a closure that captures the loop variable
local N = tonumber(arg and arg[1]) or 1000
local x
for i = 1, N do
  x = function (e) return e == i end
end
print(x(1))
